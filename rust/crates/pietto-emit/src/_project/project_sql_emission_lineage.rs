//! The column lineage of emission (Q16b): the source fields that each output of a verified plan
//! reads, which must be those of its authored lineage, and the physical columns an emission
//! contract maps source fields to (`explain --lineage --emission-contract`).
//!
//! The two sides are independent: the lineage walks the authored text, this walk follows the
//! plan's origins, the record of how its builder made every port and expression. Only value
//! roles are followed. A value the plan reads and the lineage does not name, or the reverse, is
//! a defect of one of them, and the statement is refused. Both sides build the set of source
//! fields of a column once, for all its readers.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLCapture, ProjectSQLOrigin, ProjectSQLOriginEvidence, ProjectSQLOriginRole,
    ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
};
use pietto_plan::_project::project_sql_plan_aggregation::Witness;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::_project::{project_sql_plan_results as results, project_sql_plan_sets as sets};
use pietto_plan::py::{
    ProjectSQLPlanOrProjectSQLPlanUnavailable, ProjectSQLPlanScopeOrProjectSQLPlanRef,
};
use pietto_project::_project_explain::lineage::{AuthoredLineage, FieldSet, Physical, Refusal};
use pietto_project_core::_project::model::ProjectParseCheckResult;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _read_contract, DIALECTS, plan_bundle, statement_span,
};
use crate::_project::project_sql_emission_contract::{
    self as contract, Blocker, BlockerSubject, InputError,
};
use crate::_project::{project_duckdb_contract, project_sqlite_contract};

type Ref = Arc<ProjectSQLPlanRef>;

/// The PIE-B1008 detail of a plan and a lineage that name different source fields.
pub const LINEAGE_MISMATCH: &str = "internal_lineage_mismatch";

/// The replacement of a plan's origins (feature `forge-hooks`, hook `lineage.origins`).
#[cfg(feature = "forge-hooks")]
pub type OriginsHook = fn(&ProjectSQLPlan) -> Vec<Arc<ProjectSQLOrigin>>;

/// A target's check of a field's representation.
type Representation = fn(&Value, &str, &mut Vec<Arc<InputError>>) -> bool;

/// The refusal of a verified plan whose outputs do not read the source fields that the authored
/// lineage of `owner` names, or whose lineage cannot be built.
pub(super) fn lineage_blocker(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    checked: &ProjectSQLPlanVerification,
) -> Option<Arc<Blocker>> {
    let agrees = || {
        let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &checked.plan else {
            return None;
        };
        let origins = plan.origins.as_slice();
        #[cfg(feature = "forge-hooks")]
        let replaced =
            crate::_project::forge_hooks::hook::<OriginsHook>("lineage.origins").map(|f| f(plan));
        #[cfg(feature = "forge-hooks")]
        let origins = replaced.as_deref().unwrap_or(origins);
        lineage_agrees(context, owner, plan, origins)
    };
    match agrees() {
        Some(true) => None,
        _ => Some(Arc::new(Blocker::new(
            "PIE-B1008",
            LINEAGE_MISMATCH,
            BlockerSubject::Other,
            statement_span(context, owner),
        ))),
    }
}

/// Whether each output of the plan of `owner`, by `origins`, reads the source fields that the
/// output's authored lineage names; `None` when either side does not say.
pub fn lineage_agrees(
    context: &_EmissionContext,
    owner: &ProjectDeclarationOccurrence,
    plan: &ProjectSQLPlan,
    origins: &[Arc<ProjectSQLOrigin>],
) -> Option<bool> {
    let lineage = context
        .lineage
        .get_or_init(|| AuthoredLineage::new(&context.parsed, &context.completed).ok())
        .as_ref()?;
    let owner = &owner.identity;
    let authored = lineage
        .relation(&owner.module_path, &owner.declared_name)
        .ok()?;
    if plan.exports.len() != authored.outputs.len() {
        return Some(false);
    }
    let mut walk = Walk::new(&context.ast, plan, origins, lineage);
    for (export, output) in plan.exports.iter().zip(&authored.outputs) {
        if *walk.fields(&export.r#ref)? != output.fields {
            return Some(false);
        }
    }
    Some(true)
}

struct Walk<'p> {
    ast: &'p Ast,
    lineage: &'p AuthoredLineage,
    /// The last origin of each subject: an output's own after its port's.
    origins: HashMap<&'p Ref, &'p ProjectSQLOrigin>,
    /// Each definition's output ports.
    exports: HashMap<&'p Ref, Vec<&'p Ref>>,
    expressions: HashMap<&'p Ref, &'p ProjectSQLExpression>,
    captures: HashMap<&'p Ref, &'p ProjectSQLCapture>,
    /// The operands of each expression and the arguments of each window.
    parts: HashMap<&'p Ref, Vec<&'p Ref>>,
    /// The result port behind each output port of a set operation, which has no origin of its own.
    set_outputs: HashMap<&'p Ref, &'p Ref>,
    /// The source fields of each value found so far ([`Self::fields`]).
    found: HashMap<&'p Ref, FieldSet>,
}

impl<'p> Walk<'p> {
    fn new(
        ast: &'p Ast,
        plan: &'p ProjectSQLPlan,
        origins: &'p [Arc<ProjectSQLOrigin>],
        lineage: &'p AuthoredLineage,
    ) -> Self {
        use ProjectSQLOriginRole as R;
        let mut walk = Self {
            ast,
            lineage,
            origins: HashMap::new(),
            exports: plan
                .bindings
                .definitions
                .iter()
                .map(|item| (&item.r#ref, item.exports.iter().map(|p| &p.r#ref).collect()))
                .collect(),
            expressions: plan.expressions.iter().map(|e| (e.r#ref(), e)).collect(),
            captures: plan.captures.iter().map(|c| (&c.r#ref, &**c)).collect(),
            parts: HashMap::new(),
            set_outputs: HashMap::new(),
            found: HashMap::new(),
        };
        for origin in origins {
            let ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(subject) =
                &origin.subject
            else {
                continue;
            };
            match (origin.role, origin.antecedents.as_slice()) {
                (R::Demand, _) => continue,
                (R::Operand, [parent, child]) => {
                    walk.parts.entry(parent).or_default().push(child);
                }
                (R::WindowArgument, [window, ..]) => {
                    walk.parts.entry(window).or_default().push(subject);
                }
                _ => {}
            }
            if let ProjectSQLOriginEvidence::Witness4(results::Witness::ProjectSQLResultPort(port)) =
                &origin.evidence
                && port.source.kind == ProjectSQLPlanRefKind::SetColumn
                && let Some(output) = &port.canonical
            {
                walk.set_outputs.insert(&output.r#ref, subject);
            }
            walk.origins.insert(subject, origin);
        }
        walk
    }

    /// The source fields the value at `start` reads; `None` when the origins do not say, or when
    /// the lineage names one of them nowhere. Each value on the way is found once, but for the
    /// expressions, which are part of the one value that reads them.
    fn fields(&mut self, start: &'p Ref) -> Option<&FieldSet> {
        // Each value being found, with the values it has still to add.
        let mut open: Vec<(&'p Ref, Vec<&'p Ref>, FieldSet)> = Vec::new();
        let mut opened = HashSet::new();
        let mut value = start;
        while !self.found.contains_key(start) {
            // A value made of itself has no origin.
            if !opened.insert(value) {
                return None;
            }
            let (reads, own) = self.made_of(value)?;
            open.push((value, reads, own));
            while let Some((_, reads, fields)) = open.last_mut() {
                let Some(read) = reads.last() else {
                    let (value, _, fields) = open.pop()?;
                    self.found.insert(value, fields);
                    continue;
                };
                let Some(found) = self.found.get(read) else {
                    value = read;
                    break;
                };
                fields.extend(found);
                reads.pop();
            }
        }
        self.found.get(start)
    }

    /// The values that `value` is made of, through its expressions, and the source field it is.
    fn made_of(&self, value: &'p Ref) -> Option<(Vec<&'p Ref>, FieldSet)> {
        let origin = *self.origins.get(value)?;
        let mut own = FieldSet::default();
        if origin.role == ProjectSQLOriginRole::SourcePort {
            let ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(field) = &origin.evidence
            else {
                return None;
            };
            let source = &origin.owner.identity;
            own.insert(self.lineage.number(&(
                Some(source.module_path.clone()),
                source.declared_name.clone(),
                field.evidence.name.clone(),
            ))?);
            return Some((Vec::new(), own));
        }
        let mut values = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = self.reads(value, origin)?;
        while let Some(read) = pending.pop() {
            if !seen.insert(read) {
                continue;
            }
            let origin = *self.origins.get(read)?;
            if origin.role == ProjectSQLOriginRole::Expression {
                pending.extend(self.reads(read, origin)?);
            } else {
                values.push(read);
            }
        }
        Some((values, own))
    }

    /// What the value `subject` is made of, by the role of its origin; `None` for a role that
    /// makes no value.
    fn reads(&self, subject: &'p Ref, origin: &'p ProjectSQLOrigin) -> Option<Vec<&'p Ref>> {
        use ProjectSQLOriginRole as R;
        let of = &origin.antecedents;
        Some(match origin.role {
            R::StagePort | R::LetValue | R::Projection | R::Export | R::JoinPort => {
                vec![of.first()?]
            }
            R::InputPort
            | R::GroupKey
            | R::AggregateProjection
            | R::WindowProjection
            | R::ResultPort
            | R::ResultExport => vec![of.get(1)?],
            // A literal argument, and a use without an input, read nothing.
            R::WindowUse | R::WindowArgument => of.get(1).into_iter().collect(),
            R::SetInput => vec![of.get(2)?],
            R::SetColumn => {
                let ProjectSQLOriginEvidence::Witness2(sets::Witness::ProjectSQLSetColumn(column)) =
                    &origin.evidence
                else {
                    return None;
                };
                // Of an EXCEPT only the first operand gives values.
                of.get(1..=column.value_inputs.len())?.iter().collect()
            }
            R::Aggregate => {
                let ProjectSQLOriginEvidence::Witness6(Witness::ProjectSQLAggregate(aggregate)) =
                    &origin.evidence
                else {
                    return None;
                };
                // After the arguments come the keys of its ORDER BY, which are rows.
                of.get(1..=aggregate.arguments.len())?.iter().collect()
            }
            R::Window => self.parts.get(subject).cloned().unwrap_or_default(),
            R::Collect => self.exports.get(of.get(2)?)?.clone(),
            R::Expression => self.expression(subject, of)?,
            // A set operation's column. A literal row has no field, and an unnested element and a
            // table function's column are `unknown` reads of the lineage, which reach none.
            R::StageExport => self.set_outputs.get(subject).copied().into_iter().collect(),
            R::ValuesColumn | R::Unnest => Vec::new(),
            _ => return None,
        })
    }

    fn expression(&self, subject: &'p Ref, of: &'p [Ref]) -> Option<Vec<&'p Ref>> {
        use ProjectSQLExpression as E;
        // The output ports of the block that an expression reads through its use.
        let block = || {
            let block = self.origins.get(of.get(1)?)?;
            self.exports.get(block.antecedents.first()?)
        };
        let mut reads = self.parts.get(subject).cloned().unwrap_or_default();
        match *self.expressions.get(subject)? {
            E::ProjectSQLAnyReference(read) => {
                reads.push(match (&read.r#use, read.position) {
                    (Some(_), Some(position)) => block()?.get(usize::try_from(position).ok()?)?,
                    _ => of.get(1)?,
                });
            }
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_) => reads.push(of.get(1)?),
            // Its origin leaves out the list, which the operation reads whole.
            E::ProjectSQLListOperation(read) => reads.push(&read.port),
            E::ProjectSQLRelationScalar(read) => {
                let column = &self.ast.get(read.expression).column_name;
                reads.push(block()?.iter().copied().find(|port| {
                    self.origins.get(port).is_some_and(|origin| {
                        matches!(
                            &origin.evidence,
                            ProjectSQLOriginEvidence::ProjectIROutputFieldOccurrence(field)
                                if field.evidence.name == *column
                        )
                    })
                })?);
            }
            E::ProjectSQLRelationMembership(_) => {
                let [column] = block()?.as_slice() else {
                    return None;
                };
                reads.push(column);
            }
            E::ProjectSQLCapturedField(read) => {
                // The position is that of the whole outer row, of which the capture has the
                // fields of one input.
                let capture = of.get(1)?;
                let fields = &self.captures.get(capture)?.edge.fields;
                let at = fields.iter().position(|field| *field == read.position)?;
                reads.push(self.origins.get(capture)?.antecedents.get(at + 1)?);
            }
            // Whether the block has rows, or its operands' values; an element is its list's.
            _ => {}
        }
        Some(reads)
    }
}

/// The physical columns that `argument`, an emission contract of any target, maps the project's
/// source fields to: its bytes read and bound as emission reads and binds them, for no statement.
///
/// # Errors
/// The contract's own input errors.
pub fn physical_columns(
    ast: &Ast,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    parsed: &ProjectParseCheckResult,
    argument: &PyStr,
) -> Result<Physical, Vec<Refusal>> {
    let refusals = |errors: Vec<Arc<InputError>>| -> Vec<Refusal> {
        errors
            .iter()
            .map(|error| {
                (
                    error.kind.clone(),
                    error.message.clone(),
                    error.path.clone(),
                )
            })
            .collect()
    };
    let one =
        |kind: &str, message: &str| vec![(kind.to_owned(), PyStr::from(message), None::<PyStr>)];
    let Some(root) = &parsed.pinned_root else {
        return Err(one(
            "project_resource",
            "Project trust facts are unavailable.",
        ));
    };
    let (bytes, _, _) =
        _read_contract(root, argument, None).map_err(|error| refusals(vec![error]))?;
    let (document, _) = contract::read_contract(&bytes)
        .map_err(|message| one("emission_contract_schema", &message))?;
    let bundle = plan_bundle(ast, completed).map_err(|_| {
        one(
            "emission_selector",
            "Project planning roots are unavailable.",
        )
    })?;
    let mut errors = Vec::new();
    let top = ["format", "target", "sources", "environment"];
    let Some(doc) = contract::_object(&document, &top, None, &mut errors) else {
        return Err(refusals(errors));
    };
    let admitted = |family: &str| DIALECTS.contains(&family);
    let family = contract::contract_header(doc, admitted, &mut errors)
        .and_then(|target| contract::str_of(contract::member(target, "family")))
        .filter(|family| admitted(family));
    let Some(family) = family else {
        return Err(refusals(errors));
    };
    if let Some(d) = pietto_sql::sql::warehouse::Dialect::named(family) {
        let sources = super::project_warehouse::bindings(
            d,
            ast,
            &completed.semantic_result.modules,
            &bundle.root(),
            None,
            doc,
        )
        .map_err(refusals)?;
        return Ok(physical(family, sources, |f| (f.field, f.column)));
    }
    let (scan, representation): (_, Representation) = match family {
        "duckdb" => (
            project_duckdb_contract::SCAN,
            project_duckdb_contract::_representation,
        ),
        "sqlite" => (
            project_sqlite_contract::SCAN,
            project_sqlite_contract::_representation,
        ),
        _ => ("relation_rows", contract::_representation),
    };
    let binding = contract::bind_sources(
        ast,
        &completed.semantic_result.modules,
        &bundle.root(),
        None,
        doc,
        scan,
        representation,
        |_, field, _| {
            let text = |key| contract::str_of(contract::member(field, key)).map(str::to_owned);
            text("name").zip(text("column"))
        },
        &mut errors,
    );
    // A premise of one expression names a site of one statement's plan, which nothing binds here;
    // the rest of it is checked.
    let in_sources = binding
        .raw_sources
        .iter()
        .enumerate()
        .flat_map(|(at, source)| {
            premises(
                contract::get_member(source, "premises"),
                format!("sources/{at}/premises"),
            )
        });
    let unbound: HashSet<PyStr> = premises(
        Some(contract::member(doc, "environment")),
        "environment".to_owned(),
    )
    .chain(in_sources)
    .filter(|(_, premise)| {
        contract::get_member(premise, "scope")
            .and_then(|scope| contract::get_member(scope, "kind"))
            .is_some_and(|kind| contract::is_str(kind, "expression"))
    })
    .map(|(path, _)| PyStr::from(format!("{path}/scope")))
    .collect();
    errors.retain(|error| {
        error.kind != "emission_selector"
            || !error
                .path
                .as_ref()
                .is_some_and(|path| unbound.contains(path))
    });
    if !errors.is_empty() {
        return Err(refusals(errors));
    }
    Ok(physical(family, binding.sources, |pair| pair))
}

fn physical<F>(
    family: &str,
    sources: Vec<contract::RawBinding<'_, Option<F>>>,
    mapped: impl Fn(F) -> (String, String),
) -> Physical {
    let mut columns = HashMap::new();
    for source in sources {
        let identity = &source.owner.identity;
        for field in source.fields.into_iter().flatten() {
            let (name, column) = mapped(field);
            columns.insert(
                (
                    identity.module_path.clone(),
                    identity.declared_name.clone(),
                    name,
                ),
                (source.namespace.clone(), source.name.clone(), column),
            );
        }
    }
    Physical {
        family: family.to_owned(),
        columns,
    }
}

/// The premises of one array of a contract, each with the path its errors name.
fn premises(array: Option<&Value>, path: String) -> impl Iterator<Item = (String, &Value)> {
    let items: &[Value] = match array {
        Some(Value::Array(items)) => items,
        _ => &[],
    };
    items
        .iter()
        .enumerate()
        .map(move |(at, premise)| (format!("{path}/{at}"), premise))
}
