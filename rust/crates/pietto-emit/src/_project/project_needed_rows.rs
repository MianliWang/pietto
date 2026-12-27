//! Rule set `v2` of a project: the statement of the program that `needed_rows` changed, compiled
//! from the same opened sources, in place of the authored one where both have the same columns.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, PoisonError};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, NodeId};
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use pietto_project_core::_project::project_once::ProjectProgram;
use pietto_semantic::semantic::needed_rows::{
    At, Change, OWN_KEY, Once, PARTNER_KEY, Program, Server, check_changed, check_read_once,
    first_written, needed_rows, only_adds, only_reads_once, read_once, with_added, with_one_read,
};
use pyvalue::json::{Key, Value};

use crate::_project::project_asof_joins::operands;
use crate::_project::project_premises::{Premise, outcome_premises};
use crate::_project::project_sql_emission_ast::{Producer, RowColumn, Scan, Unit};
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, loads, serialize_emission, status, with_scripts,
};
use crate::_project::project_sql_emission_contract::get_member;
use crate::_project::project_sql_emission_results::PortObject;
use crate::_project::project_sql_emission_rows::RowValue;
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// What `emit` gives for the statement `owner` once its program computes only the rows that the
/// result needs and reads each relation once; None where nothing is to be changed, or where `emit`
/// does not verify the changed statement as one of the `authored` columns and sources that relies
/// on nothing new.
pub(super) fn needed(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    dialect: &str,
    authored: &Outcome,
    emit: impl Fn(&_EmissionContext, &Arc<ProjectDeclarationOccurrence>) -> Outcome,
) -> Option<Outcome> {
    let mut program = ProjectProgram::new(&context.ast, &context.completed);
    let root = occ_def_raw(&owner.definition);
    let server = Server::of(dialect)?;
    let (added, once) = {
        let mut known = context
            .declarations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ast = &context.ast;
        (
            needed_rows(ast, &mut program, &root, &mut known, server),
            read_once(ast, &mut program, &root, &mut known, server),
        )
    };
    let written = |once: &[Once<NodeId>]| {
        let changed = changed(context, &mut program, &root, &added, once)?;
        let position = usize::try_from(owner.module_position).ok()?;
        let owner = changed.owner(position, &owner.identity.declared_name)?;
        let mut after = ProjectProgram::new(&changed.ast, &changed.completed);
        let found = occ_def_raw(&owner.definition);
        let stands = added.iter().all(|item| {
            let before: (&Ast, _, _) = (&context.ast, &mut program, &root);
            check_changed(before, (&*changed.ast, &mut after, &found), item, once)
        });
        debug_assert!(stands, "a condition does not stand where it was added");
        if !stands {
            return None;
        }
        let outcome = emit(&changed, owner);
        if let Outcome::EmissionOutcome(outcome) = &outcome {
            outcome.changed.get_or_init(|| ());
        }
        if status(&outcome) != "VERIFIED" || columns(&outcome) != columns(authored) {
            return None;
        }
        let (sources, relied) = premises(&changed.ast, &outcome)?;
        let (before, authored) = premises(&context.ast, authored)?;
        (sources == before && relied.is_subset(&authored)).then_some(outcome)
    };
    first_written(&once, !added.is_empty(), written)
}

/// The project with the conditions `added`, where each relation of `once` is read once below the
/// statement `root`.
fn changed(
    context: &_EmissionContext,
    program: &mut ProjectProgram<'_>,
    root: &NodeId,
    added: &[Change<NodeId>],
    once: &[Once<NodeId>],
) -> Option<_EmissionContext> {
    let rules = context.rules.as_ref()?;
    let mut ast = Ast::clone(&context.ast);
    let mut scripts = IndexMap::new();
    let script = |scripts: &IndexMap<_, _>, path: &pyvalue::PyStr| {
        let changed = scripts.get(path).copied();
        changed.or_else(|| rules.parsed(path))
    };
    for item in added {
        let (path, at) = place(program, *item.relation()?)?;
        let before = script(&scripts, &path)?;
        let after = with_added(&mut ast, before, &at, item, false)?;
        let adds = only_adds(&ast, before, after, &at, item);
        debug_assert!(adds, "the edit changes more than a condition");
        if !adds {
            return None;
        }
        scripts.insert(path, after);
    }
    for item in once {
        let sound = check_read_once(&context.ast, program, root, item);
        debug_assert!(sound, "a relation that is read once fails its check");
        let (reader_path, reader) = place(program, item.reader).filter(|_| sound)?;
        let (path, relation) = place(program, item.relation)?;
        let before = [script(&scripts, &reader_path)?, script(&scripts, &path)?];
        let places = [&reader, &relation];
        let after = with_one_read(&mut ast, before, places, item, false)?;
        let same = only_reads_once(&mut ast, [before, after], places, item);
        debug_assert!(same, "the edit changes more than one read");
        if !same {
            return None;
        }
        scripts.insert(reader_path, after[0]);
        scripts.insert(path, after[1]);
    }
    with_scripts(context, rules, ast, &scripts).ok()
}

/// The module of a relation, and where it stands in its script.
fn place(program: &ProjectProgram<'_>, relation: NodeId) -> Option<(pyvalue::PyStr, At)> {
    let owner = program.owner(relation)?;
    let declaration = program.owner(program.header(&relation)?)?;
    let within = &declaration.identity.declared_name;
    let within = owner.block_local().then_some(within.as_str());
    let at = At::new(&owner.identity.declared_name, within);
    Some((owner.identity.module_path.clone(), at))
}

/// What a caller sees of the columns: all but where the plan has them, and which of the two names
/// of a 64-bit whole number of MySQL it has, that of a column or that of a computed value.
fn columns(outcome: &Outcome) -> Vec<Value> {
    let document = loads(&serialize_emission(outcome));
    let Some(Value::Array(columns)) = get_member(&document, "columns") else {
        return Vec::new();
    };
    fn seen(value: &Value) -> Value {
        match value {
            Value::Object(members) => Value::Object(
                (members.iter())
                    .filter(|(key, _)| !matches!(key, Key::Str(key) if *key == "correspondence"))
                    .map(|(key, value)| (key.clone(), seen(value)))
                    .collect(),
            ),
            Value::Str(text) if *text == "my_signed_int" => Value::Str("my_bigint".into()),
            other => other.clone(),
        }
    }
    columns.iter().map(seen).collect()
}

/// The sources of a statement, and the facts of each, by its place among them.
type Relied = (Vec<String>, BTreeSet<(usize, String)>);

/// The sources of a statement in their order, by which a recoverable save names them, and the
/// declared facts of them that it relies on; None where they are not known.
fn premises(ast: &Ast, outcome: &Outcome) -> Option<Relied> {
    let (plan, found) = outcome_premises(ast, outcome)?.ok()?;
    let sources = plan.sources.iter().map(|source| {
        let name = &ast.get(source.declaration).name;
        format!("{} {name}", source.module.position)
    });
    let mut facts = BTreeSet::new();
    for (place, relied) in found.iter().enumerate() {
        for reliance in relied {
            let fact = match &reliance.subject {
                Premise::NonNull(port) => format!("not None: {}", port.identity.name),
                Premise::Collation(port) => format!("collation: {}", port.identity.name),
                Premise::Unique(key) => format!("unique: {}", ast.get(*key).name),
            };
            facts.insert((place, fact));
        }
    }
    Some((sources.collect(), facts))
}

/// Whether `name` is that of a column of keys, which no column of an authored relation can have.
#[must_use]
pub fn is_key_name(name: &str) -> bool {
    [PARTNER_KEY, OWN_KEY].contains(&name)
}

/// The name of a column of keys.
#[must_use]
pub fn key_name(column: &RowColumn) -> Option<&str> {
    let export = match column {
        RowColumn::Value(key) => &key.export,
        RowColumn::Carry(key) => &key.export,
        _ => return None,
    };
    match export {
        PortObject::Port(port) => Some(port.identity.name.as_str()),
        PortObject::Compiled(port) => Some(port.identity.name.as_str()),
        _ => None,
    }
    .filter(|name| is_key_name(name))
}

/// The name of the one output of a relation of keys.
fn key_of(unit: &Unit) -> Option<&str> {
    let Unit::Row(keys) = unit else { return None };
    let [key] = keys.columns.as_slice() else {
        return None;
    };
    key_name(key)
}

/// The groups of the rows that a partner's keys pick. PostgreSQL stores them: it takes the groups
/// of a hash JOIN for free to compute again, so it would do that for each row of another relation.
/// A test of the reader that it would take below the groups stands beside the keys (`Added::beside`).
#[allow(clippy::mutable_key_type)] // plan objects hash by identity (their address)
pub(crate) fn partner_groups(ast: &Ast, units: &[Unit]) -> HashSet<Unit> {
    let picks = |value: &RowValue| {
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            if let RowValue::SQLBlockRead(read) = value
                && read.kind == "in"
                && let Producer::Unit(keys) = &read.target.producer
                && key_of(keys) == Some(PARTNER_KEY)
            {
                return true;
            }
            pending.extend(operands(ast, value, "and").into_iter().flatten());
        }
        false
    };
    let grouped = |unit: &&Unit| {
        let Unit::Row(groups) = unit else {
            return false;
        };
        // Down to the rows that it groups.
        let mut body = groups;
        groups.aggregation.is_some()
            && loop {
                let mut tests = body.predicate.iter();
                if tests.any(|predicate| picks(&predicate.value)) {
                    break true;
                }
                body = match &body.scan {
                    Scan::Stage(read) => &read.body,
                    Scan::Named(read) => match &read.body {
                        Unit::Row(below) => below,
                        _ => break false,
                    },
                    _ => break false,
                };
                if body.aggregation.is_some() {
                    break false;
                }
            }
    };
    units.iter().filter(grouped).cloned().collect()
}
