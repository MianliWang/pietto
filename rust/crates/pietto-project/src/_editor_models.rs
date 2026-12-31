//! What an editor shows of the models of a check: the text of each path, dimension and measure, from
//! the [`catalog`](crate::_project::describe) of the models, and how a query computes the measures
//! that it reads. The members that a relation offers to completion are here too.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::Ast;
use pietto_metadata::_metadata::lineage_words::Mark;
use pietto_semantic::semantic::measure_plans::{Form, KeyProof, QueryProofs, prove};
use pietto_semantic::semantic::member_reads::{ModelReads, QueryReads};
use pietto_semantic::semantic::model::EffectiveNullability;
use pietto_semantic::semantic::total_order::JoinedRows;
use pyvalue::PyStr;

use crate::_editor_names::{EditorRelation, shown_type};
use crate::_project::describe::{
    CatalogMember, CatalogMemberKind, CatalogModel, key_text, relation_text,
};

/// What a member of a model is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EditorMemberKind {
    /// The relation that it leads to, as the model's module sees it, and whether to several rows.
    Path {
        relation: Arc<EditorRelation>,
        many: bool,
    },
    Dimension,
    Measure,
}

/// A member of a model, as completion offers it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorMember {
    pub name: String,
    pub kind: EditorMemberKind,
    /// The type of a dimension or a measure, and what the check knows of None; empty for a path.
    pub type_text: String,
    pub nullability: EffectiveNullability,
}

impl EditorMember {
    /// What it is, with its type; `optional` where the row that it is read from can be missing.
    #[must_use]
    pub fn detail(&self, optional: bool) -> String {
        let typed = |kind: &str, nullability| {
            let shown = shown_type(&self.type_text, nullability);
            format!("{kind} {shown}").trim_end().to_owned()
        };
        match &self.kind {
            EditorMemberKind::Path { relation, .. } => format!("path to {}", relation.title),
            EditorMemberKind::Dimension if optional => {
                typed("dimension", EffectiveNullability::Nullable)
            }
            EditorMemberKind::Dimension => typed("dimension", self.nullability),
            EditorMemberKind::Measure => typed("measure", self.nullability),
        }
    }
}

/// The module that declares a model, none for that of a single file, and its name there.
pub type ModelPlace = (Option<PyStr>, String);

/// A model and its members, as completion offers them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorModel {
    pub place: ModelPlace,
    pub members: Vec<EditorMember>,
}

/// How the query computes each measure that it reads, by the module and the start of the read.
pub type MeasurePlans = HashMap<(Option<PyStr>, Mark), MeasurePlan>;

/// Multiple reads can share a label. Overlap is a property of a read under the
/// query's grouping, never of a measure declaration alone.
#[derive(Clone, Debug)]
pub struct MeasurePlan {
    pub text: Arc<str>,
    pub overlaps: bool,
}

/// The model's relation and its keys, then its members.
#[must_use]
pub(crate) fn model_text(model: &CatalogModel, members: &[EditorMember]) -> String {
    let mut text = format!("model {}: {}", model.name, relation_text(&model.relation));
    let keys: Vec<_> = model.keys.iter().map(key_text).collect();
    if !keys.is_empty() {
        text.push_str(&format!("; keys {}", keys.join(", ")));
    }
    for member in members {
        text.push_str(&format!("\n  {}: {}", member.name, member.detail(false)));
    }
    text
}

/// What `member` of `model` is called: its kind and its name.
#[must_use]
pub(crate) fn member_title(member: &CatalogMember) -> String {
    let kind = match member.kind {
        CatalogMemberKind::Path { .. } => "path",
        CatalogMemberKind::Dimension { .. } => "dimension",
        CatalogMemberKind::Measure { .. } => "measure",
    };
    format!("{kind} {}", member.name)
}

/// A path: where it leads, how many rows it reaches and the key that says so.
#[must_use]
pub(crate) fn path_text(model: &CatalogModel, member: &CatalogMember) -> String {
    let title = member_title(member);
    let CatalogMemberKind::Path {
        target,
        proof,
        reverse_proof,
    } = &member.kind
    else {
        return title;
    };
    let (from, to) = (&model.relation.name, &target.name);
    let mut text = format!("{title}: {}, ", relation_text(target));
    match proof {
        Some(key) => text.push_str(&format!("at most one per {from} row ({})", key_text(key))),
        None => text.push_str(&format!("many per {from} row (no key of {to} matched)")),
    }
    if let Some(key) = reverse_proof {
        let key = key_text(key);
        text.push_str(&format!(
            "; each {to} row has at most one {from} row ({key})"
        ));
    }
    if proof.is_some() {
        text.push_str("; optional, its fields may be None");
    }
    text
}

/// A dimension or a measure with the type `shown` of its value, empty where that is not known, and
/// its definition.
#[must_use]
pub(crate) fn value_text(member: &CatalogMember, shown: &str) -> String {
    let title = member_title(member);
    let (CatalogMemberKind::Dimension { expression, .. }
    | CatalogMemberKind::Measure { expression, .. }) = &member.kind
    else {
        return title;
    };
    match shown {
        "" => format!("{title} = {expression}"),
        shown => format!("{title}: {shown} = {expression}"),
    }
}

/// Adds how each query of `reads`, those of the module at `path`, computes the measures that it reads,
/// by the starts of the reads; `rows` gives those of a query as one SELECT, none where it has no JOIN.
pub(crate) fn measure_plans(
    ast: &Ast,
    reads: &ModelReads,
    path: Option<&PyStr>,
    rows: &mut dyn FnMut(&QueryReads) -> Option<JoinedRows>,
    found: &mut MeasurePlans,
) {
    let at = |mark: Mark| (path.cloned(), mark);
    let read = |query: &&QueryReads| !query.measures.is_empty();
    for query in reads.queries.iter().filter(read) {
        let proofs = if query.branches.is_empty() {
            let (inputs, joins) = rows(query).unwrap_or_default();
            prove(ast, query, &inputs, &joins)
        } else {
            query.proofs.clone()
        };
        let (total, first) = of_total(reads, query);
        // Each names all the keys, and most reads of a query have one plan.
        let mut known: HashSet<Arc<str>> = HashSet::new();
        for (place, read) in query.measures.iter().enumerate() {
            let (mut plan, mut overlaps) = measure_plan(query, &proofs, place, first);
            plan.extend(total.iter().flat_map(|total| ["\n", total]));
            let plan = known.get(plan.as_str()).cloned().unwrap_or_else(|| {
                let plan: Arc<str> = plan.into();
                known.insert(Arc::clone(&plan));
                plan
            });
            let site = at((read.site.line, read.site.column));
            // A share is one read of the groups and one of a total.
            let plan = match found.get(&site).filter(|_| total.is_some()) {
                Some(groups) => {
                    overlaps |= groups.overlaps;
                    format!("{}\n{plan}", groups.text).into()
                }
                None => plan,
            };
            found.insert(
                site,
                MeasurePlan {
                    text: plan,
                    overlaps,
                },
            );
        }
    }
    for (read, held) in reads.totals.iter().flat_map(|query| &query.shared) {
        if let Some(plan) = found.get(&at((held.line, held.column))).cloned() {
            found.entry(at(*read)).or_insert(plan);
        }
    }
}

/// What to say of `query` where it computes a total, and the number of its first branch among those of
/// the query with the total.
fn of_total(reads: &ModelReads, query: &QueryReads) -> (Option<String>, usize) {
    let own = |name: &String| *name == query.name;
    let mut found = reads.totals.iter().filter_map(|totals| {
        let place = totals.relations.iter().position(|(name, _)| own(name))?;
        (totals.span == query.span).then(|| totals.relations.split_at(place))
    });
    let Some((before, [(_, by), ..])) = found.next() else {
        return (None, 0);
    };
    let branches = |(name, _): &(String, Vec<String>)| {
        let mut queries = reads.queries.iter();
        let own = queries.find(|other| other.name == *name && other.span == query.span);
        own.map_or(1, |own| own.branches.len().max(1))
    };
    let total = (!before.is_empty()).then(|| match by.as_slice() {
        [] => "total over all rows that where keeps".to_owned(),
        by => format!("total over the rows with the group's {}", by.join(", ")),
    });
    (total, before.iter().map(branches).sum())
}

fn measure_plan(
    query: &QueryReads,
    proofs: &QueryProofs,
    place: usize,
    first: usize,
) -> (String, bool) {
    let read = &query.measures[place];
    // The relations whose rows it counts, by the inputs of its aggregates, and how each is reached.
    let relation = |binding: &str| {
        let way = query.paths.iter().find(|path| path.binding == binding);
        let input = query.inputs.get(binding).unwrap_or(&query.relation);
        way.map_or(input, |way| &way.target).name.as_str()
    };
    let mut bindings: Vec<&str> = Vec::new();
    let parts = query.parts_of(place).into_iter();
    for call in parts.flat_map(|place| &query.measures[place].calls) {
        if !bindings.contains(&call.binding.as_str()) {
            bindings.push(&call.binding);
        }
    }
    let counted: Vec<_> = (bindings.iter())
        .map(|binding| {
            let way = query.paths.iter().find(|path| path.binding == *binding);
            let reached = way.map_or_else(String::new, |way| {
                format!(" reached from {} through {}", way.from, way.path.join("."))
            });
            format!("once per {} row{reached}", relation(binding))
        })
        .collect();
    let mut text = format!("counted {}", counted.join(", and "));
    let placed = query.branch_of(place);
    let branch = placed.and_then(|branch| query.branches.get(branch));
    let form = branch.map_or(Some(Form::Direct), |branch| branch.form);
    let grouped = match query.keys.as_slice() {
        [] => String::new(),
        keys => {
            let keys: Vec<_> = keys.iter().map(|key| key.name.as_str()).collect();
            format!(", grouped by {}", keys.join(", "))
        }
    };
    let computed = match (placed, form) {
        (Some(place), Some(form)) => {
            let anchor = branch.map_or(query.from.as_str(), |branch| &branch.binding);
            let rows = match form {
                Form::Direct => "the rows of the query".to_owned(),
                Form::Grain => format!("the rows of the query that reach {}", relation(anchor)),
                Form::DistinctKeys => {
                    let key = branch.map(|branch| proofs.grain(branch));
                    let key = key.as_ref().map(proof_text).unwrap_or_default();
                    format!("the {} rows of each group by {key}", relation(anchor))
                }
            };
            let (form, place) = (form.value(), first + place);
            format!("computed from {rows}{grouped} ({form}, branch {place})")
        }
        _ => format!("computed from several branches{grouped}"),
    };
    text.push('\n');
    text.push_str(&computed);
    let keys = proofs.overlap_keys(query, place);
    let overlaps = !keys.is_empty();
    let sums = matches!(read.aggregate.as_deref(), Some("sum" | "count"));
    if overlaps {
        let of: IndexSet<&str> = bindings.iter().map(|binding| relation(binding)).collect();
        let of: Vec<&str> = of.into_iter().collect();
        let keys: Vec<&str> = keys.into_iter().map(String::as_str).collect();
        text.push_str(&format!(
            "\nnot additive: grouped by {}, one {} row can fall in several groups",
            keys.join(", "),
            of.join(" or ")
        ));
    } else if sums && !query.keys.is_empty() {
        text.push_str("\nadditive");
    }
    (text, overlaps)
}

fn proof_text(key: &KeyProof) -> String {
    let name = key.name.as_deref().unwrap_or_default();
    format!("{name}({})", key.fields.join(", "))
}
