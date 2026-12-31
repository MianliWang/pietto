//! Splits a query whose measures need SELECTs of their own into the queries an author would
//! write: one for each set of rows that reads each row of its measures once, joined on the GROUP
//! BY keys. It runs on what [`member_reads`] wrote, before the split of windows and before types,
//! so typing, lowering, the verifier, the replay and every emitter read plain queries.
//!
//! The first of the queries has a row for each group of the author's: the one of the measures that
//! the query itself can compute, or the groups alone. Each other one gives a group one row at most,
//! so that joining them repeats and drops nothing, and a group without a row there reads None, or
//! 0 where an aggregate over no row is 0.
//!
//! [`next_plan`] chooses which rows each aggregate reads: those of the query first, then what the
//! analysis of the queries that it gave refuses. [`split_measures`] writes them, and knows names only.
//!
//! [`member_reads`]: crate::semantic::member_reads
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, CallExpr, ComparisonExpr, DottedNameExpr, Expr, FromClause,
    GroupByClause, GroupByItem, GroupingSets, Id, JoinClause, JoinOnClause, LetClause, LiteralExpr,
    LiteralValue, NameExpr, NameOrDotted, NodeId, NodeKind, SelectBody, SelectFrom, SelectItem,
    Span, WhereClause,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::_generated_names::casefold;
use crate::py::{diagnostic, span};
use crate::semantic::aggregates::{semantic_aggregate_call_name, value_over_no_rows};
use crate::semantic::grouping_sets::{MOST_FLAGS, is_flag, sets_of};
use crate::semantic::inline_functions::_tree_nodes;
use crate::semantic::known_values::{Kind, Known, known, rounds_an_average, written};
use crate::semantic::member_reads::{
    CallKey, Declared, GroupKey, MeasureCall, MeasureRead, PathUse, Place, QueryReads, call_key,
};
use crate::semantic::premises::SourceKey;
use crate::semantic::relation_schemas::_projection_output_name;
use crate::semantic::total_order::once::{Body, fixed_inputs};
use crate::semantic::total_order::{
    JoinedRows, RowFacts, RowJoin, determined, joined_rows, path_keys,
};
use crate::semantic::window_stages::totals::{Rounds, TotalNames};
use crate::semantic::window_stages::{
    ANCHORS, Clause, MEASURES, Query, Stage, StageInput, StageRules, conjunction, copied, leaves,
    readable_name, rewrite, rounds_mean, sets, shape, windows_in,
};

type Lowered<T> = Result<T, Arc<Diagnostic>>;

/// Which rows an aggregate of a measure reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// Those of the query, beside the paths that its own aggregates and keys read.
    Direct,
    /// Those of the query that reach the measure's relation, over the paths there alone.
    Grain,
    /// Those of the measure's relation, once for each group and each of its keys.
    DistinctKeys,
}

impl Form {
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Grain => "grain",
            Self::DistinctKeys => "distinct_keys",
        }
    }
}

/// A key of a relation: its name, if it is a declared one, and its fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyProof {
    pub name: Option<String>,
    pub fields: Vec<String>,
}

/// Whether a row reaches one row at most, with the declared key that says so, if one is needed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct OneRow {
    pub one: bool,
    pub key: Option<KeyProof>,
}

/// What the declared keys say of a query as one SELECT.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct QueryProofs {
    /// Each path from its source, and back.
    pub paths: Vec<(OneRow, OneRow)>,
    /// The places of the GROUP BY keys that can give a row of each measure's relations several groups
    /// of one grouping set; the measures of the same relations share them.
    overlaps: Vec<Arc<BTreeSet<usize>>>,
    /// The proof for each input before taking the union for a derived measure.
    by_binding: BTreeMap<String, Arc<BTreeSet<usize>>>,
    /// The key of [`strict_key`] of each input as a `unique(...)` declares it, where one does.
    keys: BTreeMap<String, KeyProof>,
}

impl QueryProofs {
    /// The key by which `branch` names each row of its relation once.
    #[must_use]
    pub fn grain(&self, branch: &Branch) -> KeyProof {
        let declared = self.keys.get(&branch.binding).cloned();
        declared.unwrap_or_else(|| KeyProof {
            name: None,
            fields: branch.key.clone(),
        })
    }

    /// The keys of `query` by which a row that its measure at `place` counts can be in several groups:
    /// it is in one of each grouping set too.
    #[must_use]
    pub fn overlap_keys<'q>(&self, query: &'q QueryReads, place: usize) -> Vec<&'q String> {
        let keys: BTreeSet<usize> = (query.parts_of(place).into_iter())
            .filter_map(|place| self.overlaps.get(place))
            .flat_map(|keys| keys.iter().copied())
            .collect();
        Self::group_keys(query, Some(&keys))
    }

    pub(super) fn component_keys<'q>(
        &self,
        query: &'q QueryReads,
        binding: &str,
    ) -> Option<Vec<&'q String>> {
        let overlap = self.by_binding.get(binding)?;
        Some(Self::group_keys(query, Some(overlap)))
    }

    fn group_keys<'q>(query: &'q QueryReads, overlap: Option<&BTreeSet<usize>>) -> Vec<&'q String> {
        (query.keys.iter().enumerate())
            .filter(|(at, key)| key.totalled || overlap.is_some_and(|keys| keys.contains(at)))
            .map(|(_, key)| &key.name)
            .collect()
    }
}

/// The proofs of `query`, whose rows are those of `joins` of `inputs`.
#[must_use]
pub fn prove(
    ast: &Ast,
    query: &QueryReads,
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
) -> QueryProofs {
    let declared = |(_, key): &SourceKey| KeyProof {
        name: Some(ast.get(*key).name.clone()),
        fields: ast.get(*key).field_names.clone(),
    };
    let one = |from: &str, to: &str| {
        let keys = path_keys(inputs, joins, from, to);
        OneRow {
            one: keys.is_some(),
            key: keys.iter().flatten().next().map(declared),
        }
    };
    let mut known: HashMap<BTreeSet<&str>, Arc<BTreeSet<usize>>> = HashMap::new();
    let mut by_binding = BTreeMap::new();
    let mut overlaps = Vec::new();
    for read in &query.measures {
        let of: BTreeSet<&str> = read.calls.iter().map(|call| &*call.binding).collect();
        let keys = known.entry(of).or_insert_with_key(|of| {
            let mut union = Arc::<BTreeSet<usize>>::default();
            for &binding in of {
                let keys = by_binding.entry(binding.to_owned()).or_insert_with(|| {
                    let known = determined(inputs, joins, binding);
                    Arc::new(
                        query
                            .keys
                            .iter()
                            .enumerate()
                            .filter(|(_, key)| !key.reads.is_subset(&known))
                            .map(|(at, _)| at)
                            .collect::<BTreeSet<_>>(),
                    )
                });
                if union.is_empty() {
                    union = Arc::clone(keys);
                } else if !keys.is_empty() {
                    Arc::make_mut(&mut union).extend(keys.iter().copied());
                }
            }
            union
        });
        overlaps.push(Arc::clone(keys));
    }
    QueryProofs {
        paths: (query.paths.iter())
            .map(|path| {
                let (from, to) = (&path.source, &path.binding);
                (one(from, to), one(to, from))
            })
            .collect(),
        overlaps,
        by_binding,
        keys: (inputs.iter())
            .filter_map(|(binding, rows)| {
                let fields = strict_key(rows)?;
                let [key] = &strict_key_relied(rows, &fields)[..] else {
                    return None;
                };
                let key = declared(key);
                // A project has the fields of a key in the order of the relation.
                let same = key.fields.iter().collect::<BTreeSet<_>>() == fields.iter().collect();
                same.then(|| (binding.clone(), key))
            })
            .collect(),
    }
}

/// The fields of the key by which a query names each row of a relation once: the first that is None
/// in no row, and one with a `UUID`, which is wide, or a `Bytes`, by which not every target groups,
/// only where there is no other. Any field that is None in no row names the only row of a relation.
#[must_use]
pub fn strict_key(rows: &RowFacts) -> Option<Vec<String>> {
    let field = |name: &String| rows.fields.get(name);
    let plain = |given: &Vec<String>| {
        (given.iter()).all(|name| {
            let of = field(name).and_then(|field| field.type_name.as_deref());
            !matches!(of, Some("UUID" | "Bytes"))
        })
    };
    let mut keys = Vec::new();
    for rule in rows.rules.iter().filter(|rule| rule.is_key()) {
        if rule.given.is_empty() {
            keys.extend(rows.fields.keys().map(|name| vec![name.clone()]));
        } else {
            keys.push(rule.given.clone());
        }
    }
    keys.retain(|given| {
        (given.iter()).all(|name| field(name).is_some_and(|field| !field.may_be_none))
    });
    let place = keys.iter().position(plain).unwrap_or(0);
    (place < keys.len()).then(|| keys.swap_remove(place))
}

/// The declared keys on which `key` of the rows `rows` rests.
#[must_use]
pub fn strict_key_relied(rows: &RowFacts, key: &[String]) -> Vec<SourceKey> {
    (rows.rules.iter())
        .find(|rule| rule.is_key() && (rule.given == key || rule.given.is_empty()))
        .map_or_else(Vec::new, |rule| rule.relied.clone())
}

/// The rows that each aggregate of a query's measures reads, where it is several SELECTs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct QueryPlan {
    /// By the places of the measure and of its aggregate; those left out are [`Form::Direct`].
    forms: BTreeMap<(usize, usize), Form>,
    /// The fields of the query's JOIN rows that are None in none.
    filled: BTreeSet<String>,
    /// The key of [`strict_key`] of each input.
    keys: BTreeMap<String, Vec<String>>,
    /// The fields that may be a key of a source, where the query says which.
    wanted: BTreeMap<String, Vec<String>>,
    /// The inputs of the query's own JOINs that repeat the rows of each input a measure reads.
    repeating: BTreeMap<String, BTreeSet<String>>,
    /// Paths where a target row can belong to several source rows without the other JOINs.
    repeating_paths: BTreeSet<usize>,
    proofs: QueryProofs,
}

/// The plans of the queries of one script, by their places in `ModelReads::queries`.
pub type Plans = BTreeMap<usize, QueryPlan>;

/// The plan of `query` that follows from `before`, the one by which it was analysed (none: as one
/// SELECT), where the aggregates at `apart`, places as in [`QueryPlan`], do not read each row of
/// their relation once. `rows` gives the JOIN rows of the one SELECT. `model_name` gives a model's
/// unambiguous name in the module reading it, if it has one.
///
/// # Errors
/// PIE-S2907 where a measure needs a key that its relation does not have.
pub fn next_plan<R>(
    ast: &Ast,
    query: &QueryReads,
    apart: &[(usize, usize)],
    before: Option<&QueryPlan>,
    rows: impl FnOnce() -> Option<(JoinedRows, Arc<Body<R>>)>,
    model_name: impl FnOnce(&Declared) -> Option<String>,
) -> Lowered<QueryPlan> {
    let mut plan = if let Some(before) = before {
        before.clone()
    } else {
        let ((inputs, joins), body) =
            rows().unwrap_or_else(|| (JoinedRows::default(), Arc::new(Body::Unknown)));
        let facts = joined_rows(&inputs, &joins);
        let own: BTreeSet<&String> = (query.measures.iter())
            .flat_map(|read| read.calls.iter().map(|call| &call.binding))
            .filter(|binding| query.inputs.contains_key(*binding))
            .collect();
        // A JOIN before the path can fix a key of its source. An alternate query over
        // the model loses that JOIN, so only the path's own condition can prove the way back.
        let back = |path: &PathUse| {
            let join = joins.iter().find(|join| {
                inputs
                    .get(join.target)
                    .is_some_and(|(name, _)| name == &path.binding)
            })?;
            path_keys(
                &inputs,
                std::slice::from_ref(join),
                &path.binding,
                &path.source,
            )
        };
        let plan = QueryPlan {
            forms: BTreeMap::new(),
            filled: (facts.fields.iter())
                .filter(|(_, field)| !field.may_be_none)
                .map(|(name, _)| name.clone())
                .collect(),
            keys: (inputs.iter())
                .filter_map(|(binding, rows)| Some((binding.clone(), strict_key(rows)?)))
                .collect(),
            wanted: (inputs.iter())
                .filter(|(_, rows)| strict_key(rows).is_none())
                .filter_map(|(binding, _)| {
                    Some((binding.clone(), wanted(query, &inputs, &joins, binding)?))
                })
                .collect(),
            repeating: (own.into_iter())
                .map(|binding| {
                    let mut known = determined(&inputs, &joins, binding);
                    if query.inputs.keys().any(|other| !known.contains(other)) {
                        known.extend(fixed_inputs(ast, &body, &inputs, binding));
                    }
                    let others = query.inputs.keys().filter(|other| !known.contains(*other));
                    (binding.clone(), others.cloned().collect())
                })
                .collect(),
            repeating_paths: (query.paths.iter().enumerate())
                .filter_map(|(at, path)| back(path).is_none().then_some(at))
                .collect(),
            proofs: prove(ast, query, &inputs, &joins),
        };
        // Rows that measures alone read leave the others, and so does each path beside a `first` or
        // `last` that takes no JOIN.
        let alone = |path: &PathUse| QueryReads::of_measures_alone(path);
        let joinless = !query.joinless.is_empty();
        let mut forms = BTreeMap::new();
        for (measure, read) in query.measures.iter().enumerate() {
            for (place, call) in read.calls.iter().enumerate() {
                let apart = joinless && query.over_paths.contains(&call_key(&call.span));
                if apart || plan.many(query, &call.binding, &alone) {
                    forms.insert((measure, place), Form::Grain);
                }
            }
        }
        if !forms.is_empty() {
            return Ok(QueryPlan { forms, ..plan });
        }
        plan
    };
    if apart.is_empty() {
        // Rows that no plan tells apart repeat beside an aggregate of the query's own.
        return match query.measures.first().map(|read| read.calls.len()) {
            Some(1..) => Err(plan.refusal(query, (0, 0), Form::DistinctKeys, model_name)),
            _ => Ok(plan),
        };
    }
    for place in apart {
        let call = &query.measures[place.0].calls[place.1];
        let form = plan.form(*place);
        let next = if form == Form::Direct && plan.leaves_out(query, &call.binding) {
            Form::Grain
        } else if form != Form::DistinctKeys && plan.keys.contains_key(&call.binding) {
            Form::DistinctKeys
        } else {
            return Err(plan.refusal(query, *place, form, model_name));
        };
        plan.forms.insert(*place, next);
    }
    Ok(plan)
}

impl QueryPlan {
    #[must_use]
    pub fn proofs(&self) -> &QueryProofs {
        &self.proofs
    }

    fn form(&self, place: (usize, usize)) -> Form {
        self.forms.get(&place).copied().unwrap_or(Form::Direct)
    }

    /// Whether the way to `binding` goes over a path to many rows for which `test` holds.
    fn many(&self, query: &QueryReads, binding: &str, test: &dyn Fn(&PathUse) -> bool) -> bool {
        way(query, binding)
            .any(|place| !self.proofs.paths[place].0.one && test(&query.paths[place]))
    }

    /// Whether a query of the rows at `binding` alone leaves out rows that the aggregates of the
    /// query read, but no key and no test.
    fn leaves_out(&self, query: &QueryReads, binding: &str) -> bool {
        let own: HashSet<usize> = way(query, binding).collect();
        (query.paths.iter().enumerate()).any(|(place, path)| {
            !self.proofs.paths[place].0.one && !own.contains(&place) && !shapes_groups(path)
        })
    }

    /// Why no plan computes the aggregate at `place`, whose rows `form` repeats.
    fn refusal(
        &self,
        query: &QueryReads,
        (measure, place): (usize, usize),
        form: Form,
        model_name: impl FnOnce(&Declared) -> Option<String>,
    ) -> Arc<Diagnostic> {
        let read = &query.measures[measure];
        let binding = &read.calls[place].binding;
        let path = query.paths.iter().find(|path| path.binding == *binding);
        let of = relation_of(query, binding).unwrap_or(&query.relation);
        let relation = &of.name;
        let overlap: Vec<&GroupKey> = (self.proofs.overlaps[measure].iter())
            .map(|at| &query.keys[*at])
            .collect();
        let named = |keys: &[&GroupKey]| {
            let names: Vec<&str> = keys.iter().map(|key| &*key.name).collect();
            names.join(", ")
        };
        let groups = named(&overlap);
        let over = || model_name(&read.model).map(|model| format!("a query over {model}"));
        // Starting at the defining model drops the path to it, but keeps every path
        // inside the measure. A keyless row must still reach at most one row back.
        let repeats = |call: &MeasureCall| {
            !call.row.free
                && !self.keys.contains_key(&call.binding)
                && way(query, &call.binding)
                    .take_while(|&at| query.paths[at].path.len() > read.path.len())
                    .any(|at| self.repeating_paths.contains(&at))
        };
        let alternative = match (path, groups.as_str()) {
            _ if read.calls.iter().any(repeats) => None,
            (Some(_), "") => over(),
            (Some(_), groups) => over().map(|way| format!("{way} that does not group by {groups}")),
            (None, groups) => {
                let repeating = self.repeating.get(binding);
                let repeating = repeating.filter(|inputs| !inputs.is_empty());
                // What reads the input of such a JOIN goes with it.
                let gone = |name: &String| {
                    let place = way(query, name).last();
                    let input = place.map_or(name, |place| &query.paths[place].source);
                    repeating.is_some_and(|inputs| inputs.contains(input))
                };
                let mut left = overlap;
                left.retain(|key| !key.reads.iter().any(gone));
                match (repeating, named(&left)) {
                    (None, _) if groups.is_empty() => over(),
                    (None, _) => Some(format!("a query that does not group by {groups}")),
                    (Some(_), left) if !left.is_empty() => Some(format!(
                        "a query without the JOIN that repeats them and without {left} in `group by`"
                    )),
                    _ => Some("a query without the JOIN that repeats them".to_owned()),
                }
            }
        };
        let advice = |prefix: &str| {
            alternative
                .map(|way| format!("{prefix}read the measure in {way}"))
                .unwrap_or_default()
        };
        let (code, message) = if form == Form::DistinctKeys {
            (
                "PIE-S2909",
                format!(
                    "This query has no plan that reads each {relation} row once for {}{}",
                    read.text,
                    advice("; ")
                ),
            )
        } else {
            // Only the author knows whether the fields that a JOIN compares are a key.
            let key = match (of.kind, self.wanted.get(binding)) {
                ("source", Some(fields)) => format!(
                    "; declare one, such as {relation}_key = unique({}) if every source with its shape \
                     has one row per {}",
                    fields.join(", "),
                    fields.join(" and ")
                ),
                ("source", None) => "; declare one".to_owned(),
                // Adding a source key to a projection can split rows that DISTINCT combined.
                _ => String::new(),
            };
            let grouped = match groups.as_str() {
                "" => String::new(),
                groups => format!(" (grouped by {groups})"),
            };
            (
                "PIE-S2907",
                format!(
                    "Measure {} needs a unique key of {relation} whose fields are never None: \
                     {relation} rows repeat in this query{grouped}{key}{}",
                    read.text,
                    advice(if key.is_empty() { "; " } else { ", or " })
                ),
            )
        };
        let error = Severity::Error;
        Arc::new(diagnostic(&read.site, code, error, message, None))
    }
}

/// The relation of the input or path `binding`.
fn relation_of<'a>(query: &'a QueryReads, binding: &str) -> Option<&'a Declared> {
    let path = query.paths.iter().find(|path| path.binding == binding);
    path.map(|path| &path.target)
        .or_else(|| query.inputs.get(binding))
}

/// The fields by which the JOINs of `inputs` that repeat a row of `binding` find it, which are a key
/// that it lacks where each goes from one row to many. `None` where one may be None, or no JOIN
/// takes a field of it by its value.
fn wanted(
    query: &QueryReads,
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
    binding: &str,
) -> Option<Vec<String>> {
    let (_, rows) = inputs.iter().find(|(name, _)| name == binding)?;
    let relation = relation_of(query, binding).filter(|of| of.kind == "source")?;
    let mut found = BTreeSet::new();
    for (other, _) in inputs.iter().filter(|(other, _)| other != binding) {
        if path_keys(inputs, joins, binding, other).is_some() {
            continue;
        }
        let pairs: Vec<(&str, &str)> = (joins.iter().flat_map(|join| &join.equal))
            .filter_map(|(left, right)| {
                let (left, right) = (left.split_once('.')?, right.split_once('.')?);
                match (left.0, right.0) {
                    (own, of) if own == binding && of == other => Some((left.1, right.1)),
                    (of, own) if own == binding && of == other => Some((right.1, left.1)),
                    _ => None,
                }
            })
            .collect();
        // Rows of one relation that share a field, as the orders of one customer, repeat each other.
        let peers = Some(relation) == relation_of(query, other);
        if !(peers && pairs.iter().all(|(own, field)| own == field)) {
            found.extend(pairs.into_iter().map(|(own, _)| own.to_owned()));
        }
    }
    let never_none = |name: &String| {
        rows.fields
            .get(name)
            .is_some_and(|field| !field.may_be_none)
    };
    (!found.is_empty() && found.iter().all(never_none)).then(|| found.into_iter().collect())
}

/// The places of the paths that lead to `binding`, the last first.
fn way<'a>(query: &'a QueryReads, binding: &str) -> impl Iterator<Item = usize> + 'a {
    let place = |binding: &str| (query.paths.iter()).position(|path| path.binding == binding);
    std::iter::successors(place(binding), move |last| {
        place(&query.paths[*last].source)
    })
}

/// Whether a key, a test or a value of a row reads `path`: every query of the plan has its rows.
fn shapes_groups(path: &PathUse) -> bool {
    (path.reads.iter()).any(|(_, place, _)| !matches!(place, Place::Aggregate | Place::Measure))
}

pub struct PlanRules<'a> {
    /// How the caller reads the query, and names its private relations.
    pub stage: &'a StageRules<'a>,
    pub query: &'a QueryReads,
    pub plan: &'a QueryPlan,
}

impl PlanRules<'_> {
    /// The first measure with a branch of its own.
    fn first(&self) -> Option<&MeasureRead> {
        let (measure, _) = self.plan.forms.keys().next()?;
        self.query.measures.get(*measure)
    }

    /// The refusal of the query, `why` no private relation can hold its rows.
    #[must_use]
    pub fn refused(&self, why: &str) -> Arc<Diagnostic> {
        let (text, at) = (self.first()).map_or(("a measure", &self.query.span), |read| {
            (read.text.as_str(), &read.site)
        });
        let message = format!(
            "This query computes {text} in its own plan, which cannot hold its rows: {why}; read \
             the measure in another query"
        );
        Arc::new(diagnostic(at, "PIE-S2909", Severity::Error, message, None))
    }
}

/// One of the queries, for the plan that the compiler shows and the keys that it rests on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Branch {
    pub relation: String,
    /// `None` where it holds the groups alone.
    pub form: Option<Form>,
    /// The binding whose rows its aggregates read.
    pub binding: String,
    /// The key of [`Form::DistinctKeys`].
    pub key: Vec<String>,
    /// The bindings of the paths that it joins.
    pub paths: Vec<String>,
    /// Whether it has a row for each group of the query.
    pub covers: bool,
}

pub struct MeasurePlan {
    /// Each JOIN and each `any(...)` of the query beside its copy in a private relation: the
    /// records of where a test reads another relation need one for each.
    pub copies: Vec<(NodeId, NodeId)>,
    /// Each private relation, before those that read it.
    pub below: Vec<(String, Id<SelectBody>)>,
    pub branches: Vec<Branch>,
    /// The branch that computes each measure of the query; `None` where several do.
    pub placed: Vec<Option<usize>>,
    /// The query over them, and its inputs.
    pub body: SelectBody,
    pub inputs: Vec<StageInput>,
}

/// One of the queries while it is written.
struct Part {
    form: Option<Form>,
    /// The binding whose rows its aggregates read, but for [`Form::Direct`] and the groups alone.
    binding: Option<String>,
    /// Its input in the query over them.
    input: String,
    columns: Stage,
    /// The aggregates that it computes, to find the paths that they read.
    calls: Vec<NodeId>,
}

struct Writer<'a> {
    rules: &'a PlanRules<'a>,
    body: &'a SelectBody,
    /// Each aggregate of a measure, with its form.
    planned: BTreeMap<CallKey, (Form, &'a MeasureCall)>,
    /// The input after FROM, and its relation.
    first: String,
    relation: String,
    lets: IndexMap<String, Expr>,
    keys: Vec<Expr>,
    /// The grouping sets of a GROUP BY that has several, as places among `keys`.
    sets: Vec<Vec<usize>>,
    /// The column of each key, by the shape of the key.
    key_names: IndexMap<String, String>,
    /// The columns that say in every part to which set a row belongs, each with the places of the
    /// keys whose flags it holds.
    levels: Vec<(String, Vec<usize>)>,
    /// The outputs by name, which `having` and a window read first.
    outputs: IndexMap<String, Expr>,
    parts: Vec<Part>,
    /// The calls of the windows, which are no aggregates of the groups.
    windows: HashSet<NodeId>,
    /// The query as the split of windows reads it: it knows a key by each of its spellings.
    groups: Query<'a>,
    /// Where it rounds an average: what the names in it are, and how it reads what such a `round` takes.
    names: TotalNames,
    rounds: Rounds,
    copies: RefCell<Vec<(NodeId, NodeId)>>,
}

/// The query `body` as one over private relations, by a plan that has another form than
/// [`Form::Direct`]. `known` says what the names of a query are, as far as the texts say.
///
/// # Errors
/// PIE-S2909 where it holds what such a query cannot; a tree that cannot be written again.
pub fn split_measures(
    ast: &mut Ast,
    body: &SelectBody,
    rules: &PlanRules<'_>,
    known: impl FnOnce(&mut Ast, &SelectBody) -> HashMap<String, Known>,
) -> Lowered<MeasurePlan> {
    let query = rules.query;
    let beside = |at: &Span, what: &str| {
        let text = rules.first().map_or("a measure", |read| &read.text);
        let message = format!("This query computes {text} in its own plan; {what}");
        Arc::new(diagnostic(at, "PIE-S2909", Severity::Error, message, None))
    };
    let SelectFrom::FromClause(from) = body.from_clause else {
        let what = "read the measure in a query that takes its rows `from` a relation";
        return Err(beside(span(ast, body.from_clause.raw()), what));
    };
    let from: FromClause = ast.get(from).clone();
    let relation = from.source_name.clone();
    let first = from.binding_name.unwrap_or(from.source_name);
    let lets = (body.let_clause.iter())
        .flat_map(|clause| &ast.get(*clause).bindings)
        .map(|binding| (ast.get(*binding).name.clone(), ast.get(*binding).expression))
        .collect();
    let keys: Vec<Expr> = (body.group_by_clause.iter())
        .flat_map(|clause| &ast.get(*clause).items)
        .map(|item| match ast.get(*item).key {
            NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
        })
        .collect();
    let outputs = (body.select_items.iter())
        .filter_map(|item| {
            Some((
                _projection_output_name(ast, *item)?,
                ast.get(*item).expression,
            ))
        })
        .collect();
    let windows = (roots(body).into_iter())
        .flat_map(|root| windows_in(ast, root))
        .map(|window| ast.get(window).call.raw())
        .collect();
    let calls = |(measure, read): (usize, &'_ MeasureRead)| {
        let form = move |place| rules.plan.form((measure, place));
        (0..read.calls.len()).map(form).collect::<Vec<_>>()
    };
    let forms = query.measures.iter().enumerate().flat_map(calls);
    let planned = (query.measures.iter())
        .flat_map(|read| &read.calls)
        .zip(forms)
        .map(|(call, form)| (call_key(&call.span), (form, call)))
        .collect();
    let mut groups = Query::read(ast, body, rules.stage);
    groups.expand_lets(ast)?;
    let mut names = TotalNames::default();
    let rounds = |node| Expr::of(ast, node).is_some_and(|value| rounds_mean(ast, value));
    if (roots(body).into_iter().chain(body.let_clause.map(Id::raw)))
        .any(|root| _tree_nodes(ast, root).into_iter().any(rounds))
    {
        names.known = known(ast, body);
    }
    let mut writer = Writer {
        rules,
        body,
        planned,
        first,
        relation,
        lets,
        sets: sets_of(ast, body.group_by_clause),
        keys,
        key_names: IndexMap::new(),
        levels: Vec::new(),
        outputs,
        parts: Vec::new(),
        windows,
        groups,
        names,
        rounds: Rounds::default(),
        copies: RefCell::default(),
    };
    writer.find_parts(ast);
    writer.first_part(ast);
    writer.name_keys(ast);
    let body = writer.outer(ast)?;
    writer.write(ast, body)
}

/// The clauses that read the groups.
fn roots(body: &SelectBody) -> Vec<NodeId> {
    let mut roots: Vec<NodeId> = body.select_items.iter().map(|item| item.raw()).collect();
    roots.extend(body.satisfying_clause.map(Id::raw));
    roots.extend(body.named_windows.iter().map(|window| window.raw()));
    roots.extend(body.qualify_clause.map(Id::raw));
    roots.extend(body.order_by_clause.map(Id::raw));
    roots
}

impl Writer<'_> {
    fn aggregate(&self, ast: &Ast, node: NodeId) -> Option<Id<CallExpr>> {
        let call = ast.cast::<CallExpr>(node)?;
        (!self.windows.contains(&node)
            && !is_flag(ast, Expr::CallExpr(call))
            && semantic_aggregate_call_name(ast, Expr::CallExpr(call)).is_some())
        .then_some(call)
    }

    /// The form of `call`, and what a measure says of it.
    fn planned(&self, ast: &Ast, call: Id<CallExpr>) -> (Form, Option<&MeasureCall>) {
        let found = self.planned.get(&call_key(&ast.get(call).span));
        found.map_or((Form::Direct, None), |(form, call)| (*form, Some(*call)))
    }

    /// Whether `binding` is that of a path: a query that does not read it leaves its JOIN out, where
    /// one of the author's always stands.
    fn is_path(&self, binding: &str) -> bool {
        (self.rules.query.paths.iter()).any(|path| path.binding == binding)
    }

    /// The part that computes `call`; the measures of one relation at one binding share it.
    fn part_of(&self, ast: &Ast, call: Id<CallExpr>) -> Option<usize> {
        let (form, own) = self.planned(ast, call);
        let binding = own.filter(|_| form != Form::Direct).map(|own| &own.binding);
        (self.parts.iter())
            .position(|part| part.form == Some(form) && part.binding.as_ref() == binding)
    }

    fn add(&mut self, form: Option<Form>, binding: Option<String>) {
        self.parts.push(Part {
            form,
            binding,
            input: String::new(),
            columns: Stage::default(),
            calls: Vec::new(),
        });
    }

    fn find_parts(&mut self, ast: &Ast) {
        for root in roots(self.body) {
            // A clause can read an aggregate through a `let`.
            let mut pending = vec![root];
            let mut seen = HashSet::new();
            while let Some(root) = pending.pop() {
                for node in _tree_nodes(ast, root) {
                    if let Some(name) = ast.cast::<NameExpr>(node)
                        && let Some(value) = self.lets.get(&ast.get(name).name)
                        && seen.insert(value.raw())
                    {
                        pending.push(value.raw());
                    }
                    let Some(call) = self.aggregate(ast, node) else {
                        continue;
                    };
                    let place = self.part_of(ast, call).unwrap_or_else(|| {
                        let (form, own) = self.planned(ast, call);
                        let own = own.filter(|_| form != Form::Direct);
                        let binding = own.map(|own| own.binding.clone());
                        self.add(Some(form), binding);
                        self.parts.len() - 1
                    });
                    self.parts[place].calls.push(node);
                }
            }
        }
    }

    /// Whether a part has a row for each group: it reads each row of the query, or the keys of an
    /// input that no row of the query is without.
    fn covers(&self, ast: &Ast, part: &Part) -> bool {
        if self.keys.is_empty() {
            return true;
        }
        match (part.form, &part.binding) {
            (None | Some(Form::Direct), _) | (_, None) => true,
            (Some(Form::Grain), Some(binding)) => !self.is_path(binding),
            // It has no row for the total of no row, and none of the flags.
            (Some(Form::DistinctKeys), _) if !self.sets.is_empty() => false,
            (Some(Form::DistinctKeys), Some(binding)) => {
                let joins = || self.body.join_clauses.iter().map(|join| ast.get(*join));
                let place = joins().position(|join| join.target_binding_name == *binding);
                let own = place.and_then(|place| joins().nth(place));
                let inner = own.map_or(*binding == self.first, |join| {
                    matches!(join.kind, AuthoredJoinKind::Inner | AuthoredJoinKind::Cross)
                });
                let later = joins().skip(place.map_or(0, |place| place + 1));
                inner
                    && !(later.map(|join| join.kind)).any(|kind| {
                        matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full)
                    })
            }
        }
    }

    /// Puts a part that has a row for each group first.
    fn first_part(&mut self, ast: &Ast) {
        let direct = (self.parts.iter()).position(|part| part.form == Some(Form::Direct));
        let first = direct.or_else(|| (self.parts.iter()).position(|part| self.covers(ast, part)));
        let place = first.unwrap_or_else(|| {
            self.add(None, None);
            self.parts.len() - 1
        });
        let part = self.parts.remove(place);
        self.parts.insert(0, part);
        for (number, part) in self.parts.iter_mut().enumerate() {
            // `$` cannot occur in a source identifier.
            part.input = format!("$m{number}");
        }
    }

    /// The names of the outputs, which no column of a part has: `order by` reads an output there.
    fn output_names(&self) -> BTreeSet<String> {
        self.outputs.keys().map(|name| casefold(name)).collect()
    }

    /// The column of each key has one name in all parts.
    fn name_keys(&mut self, ast: &Ast) {
        let mut names = Stage::default();
        // A query's output has no name of its `let`.
        names
            .used
            .extend(self.lets.keys().map(|name| casefold(name)));
        let outputs = self.output_names();
        for key in &self.keys {
            let name = match *key {
                Expr::NameExpr(id) => ast.get(id).name.rsplit('$').next(),
                Expr::DottedNameExpr(id) => ast.get(id).parts.last().map(String::as_str),
                _ => None,
            };
            let entry = self.key_names.entry(shape(ast, *key));
            entry.or_insert_with(|| names.free_name(name.unwrap_or("key"), &outputs));
        }
        let totalled: Vec<usize> = (0..self.keys.len())
            .filter(|key| self.sets.iter().any(|set| !set.contains(key)))
            .collect();
        for keys in totalled.chunks(MOST_FLAGS) {
            let name = names.free_name("level", &outputs);
            self.levels.push((name, keys.to_vec()));
        }
        for part in &mut self.parts {
            part.columns.used.clone_from(&names.used);
        }
    }

    /// `node` of `clause`, read of the groups, over the parts.
    fn over(&mut self, ast: &mut Ast, node: NodeId, clause: Clause) -> Lowered<NodeId> {
        let mut replace = |ast: &mut Ast, node| self.replaced(ast, node, clause);
        let read = rewrite(ast, node, &mut replace, None)?;
        self.groups.boundaries(ast, read, &self.rounds, None)
    }

    fn replaced(&mut self, ast: &mut Ast, node: NodeId, clause: Clause) -> Lowered<Option<NodeId>> {
        if let Some(call) = ast.cast::<CallExpr>(node)
            && is_flag(ast, Expr::CallExpr(call))
        {
            return self.flag(ast, call).map(Some);
        }
        if let Some(value) = Expr::of(ast, node)
            && matches!(clause, Clause::Select | Clause::Window)
            && rounds_mean(ast, value)
            && let Some(column) = self.rounded(ast, value, clause)?
        {
            return Ok(Some(column.raw()));
        }
        if let Some(call) = self.aggregate(ast, node) {
            return Ok(Some(self.value(ast, call)?.raw()));
        }
        if ast.kind(node) == NodeKind::WindowExpr && clause != Clause::Window {
            // Its keys and its value read an output before a field.
            return self.over(ast, node, Clause::Window).map(Some);
        }
        let Some(value) = Expr::of(ast, node) else {
            return Ok(None);
        };
        let output = match value {
            Expr::NameExpr(id) if clause != Clause::Select => {
                self.outputs.get(&ast.get(id).name).copied()
            }
            _ => None,
        };
        if let Some(output) = output {
            // The query over the parts still computes its windows.
            if !windows_in(ast, output.raw()).is_empty() {
                return Ok(Some(node));
            }
            let read = self.over(ast, output.raw(), Clause::Select)?;
            return self.copied(ast, read).map(Some);
        }
        let key = match value {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => {
                Some(self.groups.key_field(ast, value).unwrap_or(value))
            }
            _ => self.groups.key_of(ast, value, clause)?,
        };
        if let Some(name) = key.and_then(|key| self.key_names.get(&shape(ast, key))) {
            let parts = vec![self.parts[0].input.clone(), name.clone()];
            let span = self.place(span(ast, node));
            return Ok(Some(ast.push(DottedNameExpr { span, parts }).raw()));
        }
        let Expr::NameExpr(id) = value else {
            return Ok(None);
        };
        let Some(bound) = self.lets.get(&ast.get(id).name).copied() else {
            return Ok(None);
        };
        let read = self.over(ast, bound.raw(), Clause::Select)?;
        self.copied(ast, read).map(Some)
    }

    /// The value of the flag `call`, which the first part has for each group.
    fn flag(&mut self, ast: &mut Ast, call: Id<CallExpr>) -> Lowered<NodeId> {
        let node = ast.get(call).clone();
        let key = shape(ast, Expr::CallExpr(call));
        let outputs = self.output_names();
        let columns = &mut self.parts[0].columns;
        let name = if let Some(name) = columns.columns.get(&key) {
            name.clone()
        } else {
            let name = columns.free_name(&readable_name(ast, Expr::CallExpr(call)), &outputs);
            columns.columns.insert(key, name.clone());
            let mut arguments = Vec::new();
            for key in &node.arguments {
                let field = self.key_field(ast, *key);
                let copy = self.copied(ast, field.raw())?;
                arguments.push(Expr::of(ast, copy).unwrap_or(field));
            }
            let span = node.span.clone();
            let expression = Expr::CallExpr(ast.push(CallExpr { arguments, ..node }));
            let item = ast.push(SelectItem {
                span: span.clone(),
                alias: Some(name.clone()),
                expression,
            });
            self.parts[0].columns.items.push(item);
            name
        };
        let span = self.place(&ast.get(call).span.clone());
        let parts = vec![self.parts[0].input.clone(), name];
        Ok(ast.push(DottedNameExpr { span, parts }).raw())
    }

    /// `value`, the `round` of an average in `clause`, where one part computes it whole: that rounds as
    /// the query does without the other parts. Otherwise its aggregates are columns, which have to
    /// round alike. A Float has no digits to lose.
    fn rounded(&mut self, ast: &mut Ast, value: Expr, clause: Clause) -> Lowered<Option<Expr>> {
        let names = |parts: &[String]| self.names.known.get(&parts.join(".")).copied();
        if known(ast, value, &|parts| names(parts).unwrap_or_default()).kind == Kind::Float {
            return Ok(None);
        }
        // Over several grouping sets no part of a file computes with its aggregates: the query over the
        // parts does, and rounds the average first unless an output computes with a window and one too.
        let above = !self.sets.is_empty() && !self.rules.stage.project;
        if above && !(clause == Clause::Select && self.groups.mixes_means(ast)) {
            return Ok(None);
        }
        let calls: Option<Vec<_>> = (leaves(ast, value))
            .map(|leaf| self.aggregate(ast, leaf.raw()))
            .collect();
        if let Some(calls) = calls
            && !above
            && rounds_an_average(ast, value)
        {
            let mut parts = calls.iter().map(|call| self.part_of(ast, *call));
            let part = parts.next();
            if parts.all(|other| Some(other) == part) {
                return self.column(ast, &calls, value).map(Some);
            }
        }
        (self.groups).note_round(ast, value, clause, &self.names, &mut self.rounds);
        Ok(None)
    }

    /// The value of `call`, whose sum and count give the exact average that a `round` takes with values
    /// of other parts.
    fn value(&mut self, ast: &mut Ast, call: Id<CallExpr>) -> Lowered<Expr> {
        let value = Expr::CallExpr(call);
        let Some(input) = self.rounds.mean(ast, value) else {
            return self.column(ast, &[call], value);
        };
        let at = ast.get(call).span.clone();
        let copy = self.copied(ast, input.raw())?;
        let copy = Expr::of(ast, copy).unwrap_or(input);
        let mut part = |ast: &mut Ast, name, input| {
            let part = self.call(ast, name, vec![input], &at);
            // It reads the rows of the average, each once.
            let own = (call_key(&at), call_key(span(ast, part.raw())));
            self.rules.stage.copies.borrow_mut().push(own);
            self.column(ast, &[call], part)
        };
        let (sum, count) = (part(ast, "sum", input)?, part(ast, "count", copy)?);
        Ok(self.groups.average(ast, sum, count, &at))
    }

    /// `value`, which one part computes of its aggregates `calls`, where the query over the parts reads
    /// it.
    fn column(&mut self, ast: &mut Ast, calls: &[Id<CallExpr>], value: Expr) -> Lowered<Expr> {
        let [call, ..] = *calls else {
            return Ok(value);
        };
        let place = self.part_of(ast, call).unwrap_or(0);
        // Two of one text can read the rows of different inputs.
        let mut key = shape(ast, value);
        for call in calls {
            if let (_, Some(own)) = self.planned(ast, *call) {
                key.push_str(&own.reads());
            }
        }
        let name = if let Some(name) = self.parts[place].columns.columns.get(&key) {
            name.clone()
        } else {
            let outputs = self.output_names();
            let columns = &mut self.parts[place].columns;
            let name = columns.free_name(&readable_name(ast, value), &outputs);
            columns.items.push(ast.push(SelectItem {
                span: ast.get(call).span.clone(),
                alias: Some(name.clone()),
                expression: value,
            }));
            columns.columns.insert(key, name.clone());
            name
        };
        let at = ast.get(call).span.clone();
        let parts = vec![self.parts[place].input.clone(), name];
        let span = self.place(&at);
        let column = Expr::DottedNameExpr(ast.push(DottedNameExpr { span, parts }));
        // A `round` of an average, and the average, are None for a group without a row there.
        if place == 0 || self.keys.is_empty() || value != Expr::CallExpr(call) {
            return Ok(column);
        }
        // Any other aggregate has its value of no row.
        let zero = self.planned(ast, call).1.and_then(|own| own.zero);
        let name = semantic_aggregate_call_name(ast, value).unwrap_or_default();
        let zero = match zero {
            None if value_over_no_rows(&name) == Some("0") => {
                let (span, value) = (self.place(&at), LiteralValue::Int(0.into()));
                Some(Expr::LiteralExpr(ast.push(LiteralExpr { span, value })))
            }
            zero => zero,
        };
        Ok(match zero {
            Some(zero) => self.call(ast, "coalesce", vec![column, zero], &at),
            None => column,
        })
    }

    fn call(&self, ast: &mut Ast, name: &str, arguments: Vec<Expr>, at: &Span) -> Expr {
        written(ast, name, arguments, &|| self.place(at))
    }

    fn place(&self, at: &Span) -> Span {
        let occurrences = self.rules.stage.occurrences;
        let occurrence = occurrences.get();
        occurrences.set(occurrence + 1);
        Span {
            occurrence,
            ..at.clone()
        }
    }

    fn copied(&self, ast: &mut Ast, root: NodeId) -> Lowered<NodeId> {
        let mut reads = self.copies.borrow_mut();
        copied(ast, root, self.rules.stage.occurrences, Some(&mut reads))
    }

    /// The clauses of the query over the parts, without its inputs.
    fn outer(&mut self, ast: &mut Ast) -> Lowered<SelectBody> {
        let mut next = self.body.clone();
        for item in &mut next.select_items {
            let node: SelectItem = ast.get(*item).clone();
            let name = _projection_output_name(ast, *item);
            let value = self.over(ast, node.expression.raw(), Clause::Select)?;
            *item = ast.push(SelectItem {
                alias: name,
                expression: Expr::of(ast, value).unwrap_or(node.expression),
                ..node
            });
        }
        next.where_clause = match self.body.satisfying_clause {
            Some(clause) => {
                let (span, test) = (ast.get(clause).span.clone(), ast.get(clause).expression);
                let value = self.over(ast, test.raw(), Clause::Having)?;
                let expression = Expr::of(ast, value).unwrap_or(test);
                Some(ast.push(WhereClause { span, expression }))
            }
            None => None,
        };
        for window in &mut next.named_windows {
            let id = self.over(ast, window.raw(), Clause::Window)?;
            *window = ast.cast(id).unwrap_or(*window);
        }
        if let Some(clause) = next.qualify_clause {
            let id = self.over(ast, clause.raw(), Clause::Qualify)?;
            next.qualify_clause = ast.cast(id);
        }
        if let Some(clause) = next.order_by_clause {
            let mut node = ast.get(clause).clone();
            for item in &mut node.items {
                // The name of an output stays: the query over the parts has it too.
                let shown = matches!(ast.get(*item).expression, Expr::NameExpr(id)
                    if self.outputs.contains_key(&ast.get(id).name));
                if !shown {
                    let id = self.over(ast, item.raw(), Clause::Having)?;
                    *item = ast.cast(id).unwrap_or(*item);
                }
            }
            next.order_by_clause = Some(ast.push(node));
        }
        next.group_by_clause = None;
        next.satisfying_clause = None;
        next.let_clause = None;
        next.naming_declarations = Vec::new();
        next.join_filters = Vec::new();
        Ok(next)
    }

    fn write(self, ast: &mut Ast, mut body: SelectBody) -> Lowered<MeasurePlan> {
        let at = span(ast, self.body.from_clause.raw()).clone();
        let key = self.rules.stage.key;
        let (mut below, mut branches, mut joins) = (Vec::new(), Vec::new(), Vec::new());
        for (number, part) in self.parts.iter().enumerate() {
            let relation = format!("{MEASURES}{number}${key}");
            let mut fields = Vec::new();
            let written = match &part.binding {
                Some(binding) if part.form == Some(Form::DistinctKeys) => {
                    let anchors = format!("{ANCHORS}{number}${key}");
                    fields.extend(
                        self.rules
                            .plan
                            .keys
                            .get(binding)
                            .into_iter()
                            .flatten()
                            .cloned(),
                    );
                    let read = (binding.as_str(), fields.as_slice());
                    let totals = format!("{ANCHORS}{}${key}", self.parts.len() + number);
                    let (anchors, own) = self.over_anchors(ast, part, read, [anchors, totals])?;
                    for (name, rows) in anchors {
                        below.push((name, ast.push(rows)));
                    }
                    own
                }
                _ => self.over_rows(ast, part)?,
            };
            branches.push(Branch {
                relation: relation.clone(),
                form: part.form,
                binding: part.binding.clone().unwrap_or_else(|| self.first.clone()),
                key: fields,
                paths: written.1,
                covers: self.covers(ast, part),
            });
            below.push((relation.clone(), ast.push(written.0)));
            if number > 0 {
                joins.push(self.join(ast, part, relation, &at));
            }
        }
        body.from_clause = SelectFrom::FromClause(ast.push(FromClause {
            span: at,
            source_name: branches[0].relation.clone(),
            binding_name: Some(self.parts[0].input.clone()),
        }));
        body.join_clauses = joins;
        let placed = |read: &MeasureRead| {
            let mut found = read.calls.iter().map(|call| {
                let form = self
                    .planned
                    .get(&call_key(&call.span))
                    .map(|(form, _)| *form);
                let binding = (form != Some(Form::Direct)).then_some(&call.binding);
                (self.parts.iter())
                    .position(|part| part.form == form && part.binding.as_ref() == binding)
            });
            let first = found.next().flatten();
            first.filter(|first| found.all(|other| other == Some(*first)))
        };
        let inputs = (self.parts.iter())
            .map(|part| StageInput {
                binding: part.input.clone(),
                fields: (self.key_names.values())
                    .chain(self.levels.iter().map(|(name, _)| name))
                    .chain(part.columns.columns.values())
                    .cloned()
                    .collect(),
            })
            .collect();
        Ok(MeasurePlan {
            placed: self.rules.query.measures.iter().map(placed).collect(),
            copies: self.copies.take(),
            below,
            branches,
            body,
            inputs,
        })
    }

    /// The JOIN of a part, which gives each group one row at most.
    fn join(&self, ast: &mut Ast, part: &Part, relation: String, at: &Span) -> Id<JoinClause> {
        let present = self.present_keys(ast);
        // The total over a key and the group of its None have two rows.
        let levels = self.levels.iter().map(|(name, _)| (name, true));
        let tests = (self.key_names.values().zip(present))
            .chain(levels)
            .map(|(name, present)| {
                let mut side = |input: &str| {
                    let parts = vec![input.to_owned(), name.clone()];
                    let span = self.place(at);
                    Expr::DottedNameExpr(ast.push(DottedNameExpr { span, parts }))
                };
                let (left, right) = (side(&self.parts[0].input), side(&part.input));
                if present {
                    let (span, operator) = (self.place(at), "==".to_owned());
                    Expr::ComparisonExpr(ast.push(ComparisonExpr {
                        span,
                        left,
                        operator,
                        right,
                    }))
                } else {
                    // The groups of None are one group.
                    self.call(ast, "same_value", vec![left, right], at)
                }
            })
            .collect();
        let on = conjunction(ast, tests);
        let on_clause = on.map(|expression| {
            let span = self.place(at);
            ast.push(JoinOnClause { span, expression })
        });
        let kind = if on_clause.is_some() {
            AuthoredJoinKind::Left
        } else {
            AuthoredJoinKind::Cross
        };
        self.joined(ast, kind, relation, part.input.clone(), on_clause, at)
    }

    /// Whether each of `key_names` is a field that is None in no group of any set.
    fn present_keys(&self, ast: &Ast) -> Vec<bool> {
        let present = |key: Expr| match key {
            Expr::DottedNameExpr(id) => {
                (self.rules.plan.filled).contains(&ast.get(id).parts.join("."))
            }
            _ => false,
        };
        let of = |name: &String| {
            let own = |key: &Expr| self.key_names.get(&shape(ast, *key)) == Some(name);
            let place = self.keys.iter().position(own);
            place.is_some_and(|place| {
                self.sets.iter().all(|set| set.contains(&place))
                    && present(self.key_field(ast, self.keys[place]))
            })
        };
        self.key_names.values().map(of).collect()
    }

    fn joined(
        &self,
        ast: &mut Ast,
        kind: AuthoredJoinKind,
        relation: String,
        binding: String,
        on_clause: Option<Id<JoinOnClause>>,
        at: &Span,
    ) -> Id<JoinClause> {
        let span = self.place(at);
        ast.push(JoinClause {
            span,
            kind,
            target_relation_name: relation,
            target_binding_name: binding,
            source_binding_name: None,
            traversal_steps: Vec::new(),
            on_clause,
            target_binding_span: Some(at.clone()),
            uses_named_input: true,
            asof: false,
        })
    }

    /// The `let` names and the inputs that `roots` read, each `let` with what it reads.
    fn reads(&self, ast: &Ast, roots: &[NodeId]) -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut lets, mut inputs) = (BTreeSet::new(), BTreeSet::new());
        let mut pending = roots.to_vec();
        while let Some(root) = pending.pop() {
            for node in _tree_nodes(ast, root) {
                let name = if let Some(id) = ast.cast::<NameExpr>(node) {
                    Some(&ast.get(id).name)
                } else {
                    let id = ast.cast::<DottedNameExpr>(node);
                    id.and_then(|id| ast.get(id).parts.first())
                };
                // The row of an `any(...)` has the name of no `let` and no path here.
                let Some(name) = name else { continue };
                if let Some(value) = self.lets.get(name) {
                    if lets.insert(name.clone()) {
                        pending.push(value.raw());
                    }
                } else {
                    inputs.insert(name.clone());
                }
            }
        }
        (lets, inputs)
    }

    /// The JOINs of a part: each that the author wrote, unless `anchor` is the only input whose
    /// rows it reads, and the paths behind `read`. Those to the rows at `inner` leave out what they
    /// do not reach.
    fn joins(
        &self,
        ast: &mut Ast,
        mut read: BTreeSet<String>,
        inner: Option<&str>,
        anchor: Option<&str>,
    ) -> Lowered<(Vec<Id<JoinClause>>, Vec<String>)> {
        let mut strict: BTreeSet<String> = inner.map(str::to_owned).into_iter().collect();
        read.extend(strict.iter().cloned());
        let (mut kept, mut paths) = (Vec::new(), Vec::new());
        for join in self.body.join_clauses.iter().rev() {
            let node = ast.get(*join).clone();
            let own = &node.target_binding_name;
            let path = self.is_path(own);
            if path && !read.contains(own) || !path && anchor.is_some() || anchor == Some(own) {
                continue;
            }
            let on: Vec<NodeId> = node.on_clause.iter().map(|on| on.raw()).collect();
            let (_, behind) = self.reads(ast, &on);
            let copy = self.copied(ast, join.raw())?;
            let mut copy = ast.get(ast.cast(copy).unwrap_or(*join)).clone();
            if path {
                paths.push(own.clone());
                if strict.contains(own) {
                    strict.extend(behind.iter().cloned());
                    copy.kind = AuthoredJoinKind::Inner;
                }
            } else {
                // The number tells the JOIN of a path from the author's.
                copy.span.clone_from(&node.span);
            }
            let copy = ast.push(copy);
            self.copies.borrow_mut().push((join.raw(), copy.raw()));
            read.extend(behind);
            kept.push(copy);
        }
        kept.reverse();
        paths.reverse();
        Ok((kept, paths))
    }

    /// The GROUP BY key `key`, or the field that a `let` of its name is: no query computes it first.
    fn key_field(&self, ast: &Ast, key: Expr) -> Expr {
        let value = match key {
            Expr::NameExpr(id) => self.lets.get(&ast.get(id).name).copied(),
            _ => None,
        };
        value
            .filter(|value| matches!(value, Expr::DottedNameExpr(_)))
            .unwrap_or(key)
    }

    /// The column of each GROUP BY key, read at `input` or as the query reads it.
    fn key_items(&self, ast: &mut Ast, input: Option<&str>) -> Lowered<KeyItems> {
        let mut written = HashSet::new();
        let (mut items, mut columns) = (Vec::new(), Vec::new());
        for key in &self.keys {
            let Some(name) = self.key_names.get(&shape(ast, *key)).cloned() else {
                continue;
            };
            if !written.insert(name.clone()) {
                continue;
            }
            let at = span(ast, key.raw()).clone();
            let field = self.key_field(ast, *key);
            let read = |ast: &mut Ast| match input {
                Some(input) => {
                    let parts = vec![input.to_owned(), name.clone()];
                    let span = self.place(&at);
                    Lowered::Ok(Expr::DottedNameExpr(
                        ast.push(DottedNameExpr { span, parts }),
                    ))
                }
                None => {
                    let copy = self.copied(ast, field.raw())?;
                    Ok(Expr::of(ast, copy).unwrap_or(field))
                }
            };
            let (grouped, expression) = (read(ast)?, read(ast)?);
            if !self.sets.is_empty() && input.is_none() && grouped != *key {
                ast.note_written(grouped.raw(), key.raw());
            }
            let key = match grouped {
                Expr::NameExpr(id) => NameOrDotted::NameExpr(id),
                Expr::DottedNameExpr(id) => NameOrDotted::DottedNameExpr(id),
                _ => continue,
            };
            let span = self.place(&at);
            items.push(ast.push(GroupByItem { span, key }));
            columns.push(ast.push(SelectItem {
                span: at,
                alias: Some(name),
                expression,
            }));
        }
        Ok((items, columns))
    }

    /// The query's own rows, grouped: `items` are its keys and `columns` what it selects.
    fn rows(
        &self,
        ast: &mut Ast,
        (items, sets, columns): GroupItems,
        read: &[NodeId],
        inner: Option<&str>,
    ) -> Lowered<(SelectBody, Vec<String>)> {
        let mut roots = read.to_vec();
        roots.extend(self.keys.iter().map(|key| self.key_field(ast, *key).raw()));
        roots.extend(self.body.where_clause.map(Id::raw));
        let (lets, inputs) = self.reads(ast, &roots);
        let mut next = self.grouped(ast, items, sets, columns);
        let paths;
        (next.join_clauses, paths) = self.joins(ast, inputs, inner, None)?;
        if let SelectFrom::FromClause(from) = self.body.from_clause {
            // Each query has a clause of its own, by which its facts are found.
            let mut from = ast.get(from).clone();
            from.span = self.place(&from.span);
            next.from_clause = SelectFrom::FromClause(ast.push(from));
        }
        next.where_clause = match self.body.where_clause {
            Some(clause) => {
                let copy = self.copied(ast, clause.raw())?;
                ast.cast(copy)
            }
            None => None,
        };
        if let Some(clause) = self.body.let_clause.filter(|_| !lets.is_empty()) {
            let mut node: LetClause = ast.get(clause).clone();
            node.bindings
                .retain(|binding| lets.contains(&ast.get(*binding).name));
            let node = ast.push(node);
            let copy = self.copied(ast, node.raw())?;
            next.let_clause = ast.cast(copy);
        }
        Ok((next, paths))
    }

    /// The columns [`Self::levels`] of a query over several sets, whose keys are `items`.
    fn level_items(
        &self,
        ast: &mut Ast,
        items: &[Id<GroupByItem>],
    ) -> Lowered<Vec<Id<SelectItem>>> {
        let at = &self.body.span;
        let mut columns = Vec::new();
        for (name, places) in &self.levels {
            let mut arguments = Vec::new();
            for item in places.iter().filter_map(|place| items.get(*place)) {
                let copy = self.copied(ast, ast.get(*item).key.raw())?;
                arguments.extend(Expr::of(ast, copy));
            }
            let expression = self.call(ast, "grouping_id", arguments, at);
            columns.push(ast.push(SelectItem {
                span: at.clone(),
                alias: Some(name.clone()),
                expression,
            }));
        }
        Ok(columns)
    }

    /// The grouping sets of the query, whose first keys are its own, each with the keys `more` too.
    fn sets_with(&self, ast: &mut Ast, more: std::ops::Range<usize>) -> Vec<Id<GroupingSets>> {
        let sets = self.sets.iter();
        let sets: Vec<Vec<usize>> = sets
            .map(|set| set.iter().copied().chain(more.clone()).collect())
            .collect();
        sets::grouping_sets(ast, &self.body.span, &sets)
    }

    /// A query of the keys `items` that selects `columns`, still without its rows.
    fn grouped(
        &self,
        ast: &mut Ast,
        items: Vec<Id<GroupByItem>>,
        grouping_sets: Vec<Id<GroupingSets>>,
        columns: Vec<Id<SelectItem>>,
    ) -> SelectBody {
        let span = self.body.span.clone();
        SelectBody {
            group_by_clause: (!items.is_empty()).then(|| {
                let span = span.clone();
                ast.push(GroupByClause {
                    span,
                    items,
                    grouping_sets,
                })
            }),
            select_items: columns,
            order_by_clause: None,
            limit_clause: None,
            satisfying_clause: None,
            qualify_clause: None,
            let_clause: None,
            named_windows: Vec::new(),
            join_clauses: Vec::new(),
            distinct_clause: None,
            naming_declarations: Vec::new(),
            join_filters: Vec::new(),
            where_clause: None,
            ..self.body.clone()
        }
    }

    /// A column that counts rows: groups without an aggregate have no form.
    fn count(&self, ast: &mut Ast, names: &mut Stage, at: &Span) -> Id<SelectItem> {
        let name = names.free_name("rows", &BTreeSet::new());
        let expression = self.call(ast, "count", Vec::new(), at);
        ast.push(SelectItem {
            span: at.clone(),
            alias: Some(name),
            expression,
        })
    }

    /// A part that reads the rows of the query.
    fn over_rows(&self, ast: &mut Ast, part: &Part) -> Lowered<(SelectBody, Vec<String>)> {
        let (items, mut columns) = self.key_items(ast, None)?;
        columns.extend(self.level_items(ast, &items)?);
        columns.extend(&part.columns.items);
        if part.form.is_none() {
            let mut names = Stage::default();
            names.used.clone_from(&part.columns.used);
            let at = self.body.span.clone();
            columns.push(self.count(ast, &mut names, &at));
        }
        let inner = part.binding.as_deref();
        let sets = self.sets_with(ast, 0..0);
        self.rows(ast, (items, sets, columns), &part.calls, inner)
    }

    /// The groups with the keys of the measure's rows in each, and the part that reads those rows
    /// once for each group. Of several sets the groups of the first set hold those keys first, and
    /// those of each set the distinct ones of these.
    #[allow(clippy::type_complexity)] // each query with its paths, once
    fn over_anchors(
        &self,
        ast: &mut Ast,
        part: &Part,
        (binding, key): (&str, &[String]),
        [anchors, totals]: [String; 2],
    ) -> Lowered<(Vec<(String, SelectBody)>, (SelectBody, Vec<String>))> {
        let at = span(ast, self.body.from_clause.raw()).clone();
        let (mut items, mut columns) = self.key_items(ast, None)?;
        let mut names = Stage::default();
        names.used.clone_from(&part.columns.used);
        names
            .used
            .extend(self.key_names.values().map(|name| casefold(name)));
        let (mut fields, mut tests, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        // `$` cannot occur in a source identifier.
        let input = "$keys".to_owned();
        for field in key {
            let read = |ast: &mut Ast, input: &str, name: &str| {
                let parts = vec![input.to_owned(), name.to_owned()];
                let span = self.place(&at);
                ast.push(DottedNameExpr { span, parts })
            };
            // A field by which the query groups has its column.
            let own = Expr::DottedNameExpr(read(ast, binding, field));
            let own = self.groups.key_field(ast, own);
            let own = own.and_then(|key| self.key_names.get(&shape(ast, key)).cloned());
            // A subtotal can omit a grouped key. Keep its row identity in a separate column.
            let grouped = own.is_some();
            let name = if let Some(name) = own.filter(|_| self.sets.is_empty()) {
                name
            } else {
                let name = names.free_name(field, &BTreeSet::new());
                if !grouped {
                    let key = NameOrDotted::DottedNameExpr(read(ast, binding, field));
                    let span = self.place(&at);
                    items.push(ast.push(GroupByItem { span, key }));
                }
                let expression = Expr::DottedNameExpr(read(ast, binding, field));
                fields.push(expression.raw());
                columns.push(ast.push(SelectItem {
                    span: at.clone(),
                    alias: Some(name.clone()),
                    expression,
                }));
                name
            };
            let left = Expr::DottedNameExpr(read(ast, &input, &name));
            let right = Expr::DottedNameExpr(read(ast, binding, field));
            let (span, operator) = (self.place(&at), "==".to_owned());
            tests.push(Expr::ComparisonExpr(ast.push(ComparisonExpr {
                span,
                left,
                operator,
                right,
            })));
            kept.push(name);
        }
        columns.push(self.count(ast, &mut names, &at));
        let one = Vec::new();
        let (rows, mut read_paths) = self.rows(ast, (items, one, columns), &fields, None)?;
        let from = |ast: &mut Ast, source_name: String| {
            SelectFrom::FromClause(ast.push(FromClause {
                span: self.place(&at),
                source_name,
                binding_name: Some(input.clone()),
            }))
        };
        // A column of the relation below, as a key and as what a query selects.
        let column = |ast: &mut Ast, name: &str| {
            let read = |ast: &mut Ast| {
                let parts = vec![input.clone(), name.to_owned()];
                let span = self.place(&at);
                ast.push(DottedNameExpr { span, parts })
            };
            let key = NameOrDotted::DottedNameExpr(read(ast));
            let expression = Expr::DottedNameExpr(read(ast));
            let span = self.place(&at);
            let item = SelectItem {
                span: at.clone(),
                alias: Some(name.to_owned()),
                expression,
            };
            (ast.push(GroupByItem { span, key }), ast.push(item))
        };
        let mut below = vec![(anchors, rows)];
        if !self.sets.is_empty() {
            let (mut items, mut columns) = self.key_items(ast, Some(&input))?;
            columns.extend(self.level_items(ast, &items)?);
            let keys = items.len();
            for name in &kept {
                let (item, read) = column(ast, name);
                items.push(item);
                columns.push(read);
            }
            columns.push(self.count(ast, &mut names, &at));
            let sets = self.sets_with(ast, keys..items.len());
            let mut rows = self.grouped(ast, items, sets, columns);
            rows.from_clause = from(ast, below[0].0.clone());
            below.push((totals, rows));
        }

        let (mut items, mut columns) = self.key_items(ast, Some(&input))?;
        for (name, _) in &self.levels {
            let (item, read) = column(ast, name);
            items.push(item);
            columns.push(read);
        }
        columns.extend(&part.columns.items);
        let mut own = self.grouped(ast, items, Vec::new(), columns);
        let (_, read) = self.reads(ast, &part.calls);
        let (mut joins, paths) = self.joins(ast, read, None, Some(binding))?;
        let on_clause = conjunction(ast, tests).map(|expression| {
            let span = self.place(&at);
            ast.push(JoinOnClause { span, expression })
        });
        let joins_of = |join: &Id<JoinClause>| {
            let join = ast.get(*join);
            (join.target_binding_name == binding).then(|| join.target_relation_name.clone())
        };
        let relation = self.body.join_clauses.iter().find_map(joins_of);
        let relation = relation.unwrap_or_else(|| self.relation.clone());
        let kind = AuthoredJoinKind::Inner;
        let anchor = self.joined(ast, kind, relation, binding.to_owned(), on_clause, &at);
        joins.insert(0, anchor);
        own.join_clauses = joins;
        own.from_clause = from(ast, below[below.len() - 1].0.clone());
        read_paths.extend(paths);
        Ok((below, (own, read_paths)))
    }
}

type KeyItems = (Vec<Id<GroupByItem>>, Vec<Id<SelectItem>>);
type GroupItems = (
    Vec<Id<GroupByItem>>,
    Vec<Id<GroupingSets>>,
    Vec<Id<SelectItem>>,
);
