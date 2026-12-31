//! What the queries with `total(...)` read of models, for the pass that writes each as relations
//! ([`window_stages::totals`]): it runs before the reads of members are written out, so that each of
//! those is a query that reads members itself.
//!
//! [`window_stages::totals`]: crate::semantic::window_stages::totals

use super::*;
use crate::semantic::aggregates::is_semantic_aggregate_call;
use crate::semantic::window_stages::totals::{
    QueryTotals, TotalNames, TotalRules, Totalled, reads_total, split_for_check,
};
use crate::semantic::window_stages::{
    StageRules, file_inputs, moved_uses, rewrite, stage_table, total_keys,
};

/// Whether `script` declares a callable `total` that is still called by its name once every `def`
/// is written out: no call of it is a total of the query then.
#[must_use]
pub fn hides_total(ast: &Ast, script: Id<Script>) -> bool {
    let script = ast.get(script);
    let named = |name: &str| MEASURE_FUNCTION_NAMES.contains(&name);
    (script.definitions.iter()).any(|definition| match *definition {
        Definition::ConstraintDef(id) => named(&ast.get(id).name),
        Definition::DeriveDef(id) => named(&ast.get(id).name),
        _ => false,
    }) || (script.relationship_templates.iter()).any(|&id| named(&ast.get(id).name))
}

/// Whether the tree `root` holds a call of `total`.
#[must_use]
pub fn calls_total(ast: &Ast, root: NodeId) -> bool {
    (_tree_nodes(ast, root).into_iter()).any(|node| is_total(ast, node))
}

/// Whether [`without_totals`] has anything to read in `owner`.
#[must_use]
pub fn may_read_totals(ast: &Ast, owner: NodeId, shares: bool) -> bool {
    shares || body_of(ast, owner).is_some_and(|body| reads_total(ast, &body))
}

/// `owner`, a table, a query or a body, as the relations that compute its totals and the query over
/// them, or `None` where it reads none. `shares` says whether a model has a measure that takes one.
///
/// # Errors
/// A measure that cannot be written out, or a total that cannot be split.
/// Report recoverable errors from the returned query alongside those of its relations.
pub fn without_totals(
    ast: &mut Ast,
    owner: NodeId,
    rules: &ReadRules<'_>,
    stages: &StageRules<'_>,
    shares: bool,
) -> Lowered<Option<Totalled>> {
    let Some(mut body) = body_of(ast, owner) else {
        return Ok(None);
    };
    let original = body.select_items.clone();
    let mut owner = owner;
    let mut reader = Reader::of(ast, &body, rules, false);
    if let Some(reader) = reader.as_mut().filter(|_| shares)
        && let Some(opened) = reader.with_shares(ast, &body)?
    {
        body = opened;
        owner = with_reads(ast, owner, body.clone());
    }
    if !reads_total(ast, &body) {
        return Ok(None);
    }
    let mut names = TotalNames::default();
    let mut errors = Vec::new();
    if let Some(reader) = &mut reader {
        // A binding can also name a model path. Check the written reads
        // before a qualified expression can collapse to a computed key.
        // Keep checking the other inputs even if the key has two meanings.
        if let Err(refused) = reader.reads_member(ast, &body, &clauses(&body)) {
            errors = refused;
        }
        reader.total_names(ast, &body, &mut names);
    }
    known_names(ast, &body, rules, &mut names);
    let rules = TotalRules {
        stages,
        names: &names,
    };
    let mut split = split_for_check(ast, owner, &rules, errors)?;
    if let Some(split) = &mut split {
        rollups::selected(ast, &original, &body, &names, &mut split.totals.reads);
    }
    Ok(split)
}

/// Adds what the names that the groups of `body` read are, as far as the texts say.
fn known_names(ast: &mut Ast, body: &SelectBody, rules: &ReadRules<'_>, names: &mut TotalNames) {
    let (inputs, _) = inputs_of(ast, body);
    let relations: HashMap<String, Arc<Relation>> = (inputs.into_values())
        .filter_map(|name| Some((name.clone(), (rules.relations)(ast, &name)?)))
        .collect();
    let known = input_names(ast, body, &|_, name, parts| match parts {
        [field] => Some((*relations.get(name)?.fields.get(field)?, false)),
        _ => None,
    });
    names.known = known.into_iter().chain(names.known.drain()).collect();
}

/// What each name reads, before splitting the groups across totals or windows.
pub fn input_names(
    ast: &mut Ast,
    body: &SelectBody,
    names: RowNames<'_>,
) -> HashMap<String, Known> {
    let mut roots = values(body);
    roots.extend(body.group_by_clause.map(Id::raw));
    // As if each were an output.
    let mut shown = body.clone();
    let mut read = IndexMap::new();
    for root in roots {
        for node in _tree_nodes(ast, root) {
            if let Some((parts, name)) = parts_of(ast, node).zip(Expr::of(ast, node)) {
                read.entry(parts.join(".")).or_insert(name);
            }
        }
    }
    shown.select_items = (read.into_iter())
        .map(|(name, expression)| {
            let span = span(ast, expression.raw()).clone();
            let alias = Some(name);
            ast.push(SelectItem {
                span,
                alias,
                expression,
            })
        })
        .collect();
    select_fields(ast, &shown, names).into_iter().collect()
}

/// As [`input_names`] for a file whose model members are already written out.
pub(crate) fn file_names(
    ast: &mut Ast,
    script: Id<Script>,
    body: &SelectBody,
) -> HashMap<String, Known> {
    let relations = FileRelations::of(ast, script, &[]);
    input_names(ast, body, &|ast, name, parts| {
        relations.known(ast, name, parts)
    })
}

/// The row of a member: the name of its model, its binding and its relation.
type OfRow<'a> = (&'a str, &'a str, &'a str);

impl Reader<'_> {
    /// What the name `parts` of the query reads of a model, or the field that it is.
    fn read_at(
        &mut self,
        ast: &mut Ast,
        scopes: &Scopes,
        node: NodeId,
        parts: &[String],
        at: &Span,
    ) -> Option<Found> {
        // The ordinary member pass diagnoses a name with several meanings.
        if self.meanings(ast, scopes, node, parts, None).len() != 1 {
            return None;
        }
        (self.find(ast, parts, &Row::Query, at, Place::Measure))
            .ok()
            .flatten()
    }

    /// Whether the text `value` of a member, or that of one that it reads, has a node for which
    /// `test` holds.
    fn holds(
        &mut self,
        ast: &mut Ast,
        value: Expr,
        (own, binding, relation): OfRow<'_>,
        test: &dyn Fn(&Ast, NodeId) -> bool,
        seen: &mut HashSet<(String, String)>,
    ) -> bool {
        let nodes = _tree_nodes(ast, value.raw());
        if nodes.iter().any(|node| test(ast, *node)) {
            return true;
        }
        let scopes = Scopes::of(ast, value.raw(), Place::Measure);
        for node in nodes {
            let Some(parts) = parts_of(ast, node)
                .filter(|parts| scopes.place(node, &parts[0]) == Some(Place::Measure))
            else {
                continue;
            };
            let at = span(ast, node).clone();
            let row = Row::Member {
                own,
                binding,
                relation,
                other: None,
            };
            let Ok(Some(Found::Value {
                binding,
                relation,
                name,
                own,
                value,
            })) = self.find(ast, &parts, &row, &at, Place::Measure)
            else {
                continue;
            };
            if seen.insert((relation.clone(), name))
                && self.holds(ast, value, (&own, &binding, &relation), test, seen)
            {
                return true;
            }
        }
        false
    }

    /// `body` with the text of each measure that takes a total in the place of its read, or `None`
    /// where it reads none. The names in a text start at an input of the query.
    fn with_shares(&mut self, ast: &mut Ast, body: &SelectBody) -> Lowered<Option<SelectBody>> {
        let mut found: HashMap<NodeId, NodeId> = HashMap::new();
        let late = late(body);
        let mut next = body.clone();
        for root in values(body) {
            let scopes = Scopes::of(ast, root, Place::Key);
            let late = (late.contains(&Some(root)), self.grouped);
            for node in _tree_nodes(ast, root) {
                // In an aggregate it is refused as any measure is.
                let Some(parts) = parts_of(ast, node).filter(|parts| {
                    scopes.place(node, &parts[0]) == Some(Place::Key)
                        && !scopes.reads_output(node, parts, late, &self.outputs)
                }) else {
                    continue;
                };
                let at = span(ast, node).clone();
                let Some(Found::Value {
                    binding,
                    relation,
                    name,
                    own,
                    value,
                }) = self.read_at(ast, &scopes, node, &parts, &at)
                else {
                    continue;
                };
                let row = (&*own, &*binding, &*relation);
                if self.holds(ast, value, row, &is_total, &mut HashSet::new()) {
                    self.enter(ast, (&relation, &name), value, &at)?;
                    let text = self.with_names(ast, value, row, &at, node)?;
                    self.within.pop();
                    let place = || self.copy_of(&at);
                    let measure = |ast: &Ast, value: Expr| {
                        (_tree_nodes(ast, value.raw()).into_iter())
                            .any(|node| parts_of(ast, node).is_some())
                    };
                    found.insert(node, none_over_zero(ast, text, &measure, &place).raw());
                }
            }
        }
        if found.is_empty() {
            return Ok(None);
        }
        let written = |ast: &mut Ast, root: NodeId| {
            // No measure that takes a total stands in an `any(...)`.
            let mut text = |_: &mut Ast, node| Ok(found.get(&node).copied());
            let next = rewrite(ast, root, &mut text, None);
            next.map_err(|refusal| vec![refusal])
        };
        for item in &mut next.select_items {
            let mut node = ast.get(*item).clone();
            let value = written(ast, node.expression.raw())?;
            if value != node.expression.raw() && node.alias.is_none() {
                node.alias = parts_of(ast, node.expression.raw()).and_then(|mut parts| parts.pop());
            }
            node.expression = Expr::of(ast, value).unwrap_or(node.expression);
            *item = ast.push(node);
        }
        for window in &mut next.named_windows {
            let id = written(ast, window.raw())?;
            *window = ast.cast(id).unwrap_or(*window);
        }
        macro_rules! clause {
            ($field:ident) => {
                if let Some(clause) = next.$field {
                    let id = written(ast, clause.raw())?;
                    next.$field = ast.cast(id);
                }
            };
        }
        clause!(satisfying_clause);
        clause!(qualify_clause);
        clause!(order_by_clause);
        Ok(Some(next))
    }

    /// The text `value` of a member that takes a total, for the query that reads it at `read`: each
    /// name in it as that query writes it, and the text of a member that takes one too in its place.
    fn with_names(
        &mut self,
        ast: &mut Ast,
        value: Expr,
        (own, binding, relation): OfRow<'_>,
        at: &Span,
        read: NodeId,
    ) -> Lowered<Expr> {
        let scopes = Scopes::of(ast, value.raw(), Place::Measure);
        let mut names: HashMap<NodeId, NodeId> = HashMap::new();
        for node in _tree_nodes(ast, value.raw()) {
            if reads_a_relation(ast, node) {
                // An error of its model.
                return Err(Vec::new());
            }
            let Some(parts) = parts_of(ast, node)
                .filter(|parts| scopes.place(node, &parts[0]) == Some(Place::Measure))
            else {
                continue;
            };
            let row = Row::Member {
                own,
                binding,
                relation,
                other: None,
            };
            let Some(found) = self.find(ast, &parts, &row, at, Place::Measure)? else {
                continue;
            };
            let (binding, name) = match found {
                Found::Field(binding, name) => (binding, name),
                Found::Value {
                    binding,
                    relation,
                    name,
                    own,
                    value,
                } => {
                    let row = (&*own, &*binding, &*relation);
                    if self.holds(ast, value, row, &is_total, &mut HashSet::new()) {
                        self.enter(ast, (&relation, &name), value, at)?;
                        let text = self.with_names(ast, value, row, at, read)?;
                        self.within.pop();
                        names.insert(node, text.raw());
                        continue;
                    }
                    (binding, name)
                }
            };
            let mut parts = way_to(self.paths.values(), &binding);
            parts.push(name);
            let span = self.copy_of(at);
            let name = ast.push(DottedNameExpr { span, parts }).raw();
            ast.note_written(name, read);
            names.insert(node, name);
        }
        let mut failed = None;
        let mut visit = |ast: &mut Ast, before: NodeId, after: NodeId| {
            if let Some(name) = names.get(&before) {
                return *name;
            }
            if ast.node(after).span().is_none() {
                return after;
            }
            ast.replace_span(after, self.copy_of(at))
                .unwrap_or_else(|error| {
                    failed = Some(refusal_at(at, "PIE-S2908", error.to_string()));
                    after
                })
        };
        let text = _rebuild(ast, value.raw(), &mut visit, None);
        failed.map_or(Ok(Expr::of(ast, text).unwrap_or(value)), Err)
    }

    /// A private projection of one aggregate of a measure. Resolve the member
    /// in this relation first, so the binding and row proof are its own.
    pub(super) fn project_measure(
        &mut self,
        ast: &mut Ast,
        call: Id<CallExpr>,
        part: &str,
    ) -> Lowered<NodeId> {
        let missing = || {
            refusal(
                ast,
                call.raw(),
                "PIE-S2908",
                "A total needs the aggregate of its measure".to_owned(),
            )
        };
        let kind = ["sum", "count"]
            .into_iter()
            .find(|name| part.ends_with(name));
        let index = part
            .trim_end_matches(char::is_alphabetic)
            .parse::<usize>()
            .map_err(|_| missing())?;
        let [body] = ast.get(call).arguments[..] else {
            return Err(missing());
        };
        let mut nodes = _tree_nodes(ast, body.raw())
            .into_iter()
            .filter_map(|node| ast.cast::<CallExpr>(node))
            .filter(|id| {
                is_semantic_aggregate_call(ast, Expr::CallExpr(*id))
                    && !_two_value_extremum(ast, id.raw())
            });
        let id = nodes.nth(index).ok_or_else(missing)?;
        let mut node = ast.get(id).clone();
        let read = self.measures.last_mut().ok_or_else(missing)?;
        read.part = Some(index);
        read.calls.retain(|item| item.span == node.span);
        if read.calls.is_empty() {
            return Err(missing());
        }
        if let Some(kind) = kind {
            node.callee = self.callee(ast, kind, &node.span);
            let new = ast.push(node);
            if kind == "sum" {
                let at = ast.get(new).span.clone();
                let zero = sum_zero(ast, new, &|parts| self.field_known(parts), &|| {
                    self.copy_of(&at)
                });
                if let Some(read) = self.measures.last_mut() {
                    for item in &mut read.calls {
                        item.zero = Some(zero);
                    }
                }
            }
            return Ok(new.raw());
        }
        Ok(id.raw())
    }

    /// Adds what the names of the clauses of `body` read, but for those of its rows.
    fn total_names(&mut self, ast: &mut Ast, body: &SelectBody, names: &mut TotalNames) {
        let mut roots = values(body);
        roots.extend(body.group_by_clause.map(Id::raw));
        let mut fractions = Vec::new();
        for root in roots {
            let scopes = Scopes::of(ast, root, Place::Key);
            for node in _tree_nodes(ast, root) {
                let Some(parts) =
                    parts_of(ast, node).filter(|parts| scopes.place(node, &parts[0]).is_some())
                else {
                    continue;
                };
                let text = parts.join(".");
                if names.ways.contains_key(&text) || names.measures.contains(&text) {
                    continue;
                }
                let at = span(ast, node).clone();
                let (binding, name) = match self.read_at(ast, &scopes, node, &parts, &at) {
                    Some(Found::Field(binding, name)) => {
                        let read = [binding, name];
                        names.known.insert(text.clone(), self.field_known(&read));
                        let [binding, name] = read;
                        (binding, name)
                    }
                    Some(Found::Value {
                        binding,
                        relation,
                        name,
                        own,
                        value,
                    }) => {
                        let row = (&*own, &*binding, &*relation);
                        let aggregates = |ast: &Ast, node| {
                            Expr::of(ast, node)
                                .is_some_and(|value| is_semantic_aggregate_call(ast, value))
                        };
                        if self.holds(ast, value, row, &aggregates, &mut HashSet::new()) {
                            names.measures.insert(text.clone());
                            names.known.insert(
                                text.clone(),
                                known(ast, value, &|parts| {
                                    let parts = of_own_row(&own, parts);
                                    (self.rules.names)(ast, &relation, parts)
                                        .map(|(known, _)| known)
                                        .unwrap_or_default()
                                }),
                            );
                            let divides = |ast: &Ast, node| match Expr::of(ast, node) {
                                Some(Expr::BinaryExpr(id)) => {
                                    matches!(ast.get(id).operator.as_str(), "/" | "%")
                                }
                                Some(Expr::CallExpr(id)) => callee_name(ast, id) == "avg",
                                _ => false,
                            };
                            if self.holds(ast, value, row, &divides, &mut HashSet::new()) {
                                fractions.push((
                                    text.clone(),
                                    at,
                                    Found::Value {
                                        binding: binding.clone(),
                                        relation,
                                        name: name.clone(),
                                        own,
                                        value,
                                    },
                                ));
                            }
                        }
                        (binding, name)
                    }
                    None => {
                        // Two meanings: the relation that reads it says so.
                        if self.meanings(ast, &scopes, node, &parts, None).len() > 1 {
                            names.measures.insert(text);
                        }
                        continue;
                    }
                };
                let mut way = way_to(self.paths.values(), &binding);
                way.push(name);
                names.ways.insert(text, way.join("."));
            }
        }
        for (name, at, member) in fractions {
            if let Ok(value) = self.found(ast, member, &at, Place::Measure, None) {
                names.fractions.insert(name, value);
                // Only the member reader knows the bindings in the expanded text.
                let mut remember = |input| {
                    let kind = known(ast, input, &|parts| self.field_known(parts)).kind;
                    names.member_kinds.insert(input, kind);
                };
                for node in _tree_nodes(ast, value.raw()) {
                    if let Some(id) = ast.cast::<BinaryExpr>(node)
                        && ast.get(id).operator == "/"
                    {
                        remember(ast.get(id).left);
                        remember(ast.get(id).right);
                    } else if let Some(id) = ast.cast::<CallExpr>(node)
                        && callee_name(ast, id) == "avg"
                        && let [input] = ast.get(id).arguments[..]
                    {
                        remember(input);
                    }
                }
            }
        }
    }
}

/// The clauses that read the groups.
fn values(body: &SelectBody) -> Vec<NodeId> {
    let mut found: Vec<NodeId> = body.select_items.iter().map(|item| item.raw()).collect();
    found.extend(body.named_windows.iter().map(|window| window.raw()));
    found.extend(late(body).into_iter().flatten());
    found
}

/// The declared member of an aggregate named by [`without_aggregates`].
/// A source identifier cannot contain `$`.
pub(super) fn declared_member(name: &str) -> &str {
    name.split_once('$').map_or(name, |(member, _)| member)
}

/// The text `value` of the member `name` of the model `own`, which takes a total, with each
/// aggregate in it as a member of its own, which `found` gains: a query that writes the text out reads
/// the rows of the model there, as in any measure.
pub(super) fn without_aggregates(
    ast: &mut Ast,
    (own, name): (&str, &str),
    value: Expr,
    found: &mut HashMap<String, Member>,
) -> Expr {
    let mut names: HashMap<String, String> = HashMap::new();
    let mut member = |ast: &mut Ast, node| {
        let Some(value) = Expr::of(ast, node).filter(|value| {
            is_semantic_aggregate_call(ast, *value) && !_two_value_extremum(ast, value.raw())
        }) else {
            return Ok(None);
        };
        let text = encode_shape(ast, node).unwrap_or_else(|_| format!("{node:?}"));
        let next = names.len();
        let hidden = names.entry(text).or_insert_with(|| {
            // `$` cannot occur in a source identifier.
            let hidden = format!("{name}${next}");
            let own = own.to_owned();
            found.insert(hidden.clone(), Member::Value { own, value });
            hidden
        });
        let (span, name) = (span(ast, node).clone(), hidden.clone());
        Ok(Some(ast.push(NameExpr { span, name }).raw()))
    };
    let written = rewrite(ast, value.raw(), &mut member, None);
    // A tree that cannot be written again is refused where the query reads it.
    (written.ok())
        .and_then(|written| Expr::of(ast, written))
        .unwrap_or(value)
}

/// The queries of a file with totals, written as the relations that compute them.
pub(super) struct ScriptTotals {
    pub script: Id<Script>,
    pub uses: Vec<Arc<AnyUseInfo>>,
    pub tests: HashMap<NodeId, Id<AnyExpr>>,
    pub totals: Vec<QueryTotals>,
    /// The queries that no relations compute, with what each refuses.
    pub refused: Vec<(NodeId, Vec<Arc<Diagnostic>>)>,
}

/// [`without_totals`] over every table and query of a file.
pub(super) fn script_totals(
    ast: &mut Ast,
    script: Id<Script>,
    rules: &ReadRules<'_>,
    uses: &[Arc<AnyUseInfo>],
    shares: bool,
    observer: OccurrenceObserver<'_>,
) -> ScriptTotals {
    let whole = ast.get(script).clone();
    let mut found = ScriptTotals {
        script,
        uses: uses.to_vec(),
        tests: rules.tests.clone(),
        totals: Vec::new(),
        refused: Vec::new(),
    };
    let keys = total_keys(ast, script);
    let (reads, calls) = (ModelReads::default(), RefCell::default());
    let mut definitions = Vec::new();
    let mut copies = Vec::new();
    for (definition, key) in whole.definitions.iter().zip(&keys) {
        let owner = TableDefOrQueryDef::of(*definition);
        let name = owner.and_then(|owner| ast.node(owner.raw()).text_field("name"));
        let Some(owner) = owner.filter(|owner| {
            !name.is_some_and(is_hidden_query) && may_read_totals(ast, owner.raw(), shares)
        }) else {
            definitions.push(*definition);
            continue;
        };
        let name = name.unwrap_or_default().to_owned();
        let inputs = file_inputs(ast, script, owner.raw());
        let stages = StageRules {
            project: false,
            key,
            inputs: &inputs,
            occurrences: rules.occurrences,
            unsplittable: None,
            reads: &reads,
            copies: &calls,
        };
        match without_totals(ast, owner.raw(), rules, &stages, shares) {
            Ok(None) => definitions.push(*definition),
            Ok(Some(totalled)) => {
                for (name, body) in totalled.below {
                    let table = stage_table(ast, &name, body);
                    definitions.extend(table.map(|table| Definition::TableDef(ast.push(table))));
                }
                definitions.extend(Definition::of(ast, totalled.owner));
                copies.extend(totalled.copies);
                if totalled.totals.relations.is_empty() && totalled.totals.errors.is_empty() {
                    continue;
                }
                found.totals.push(QueryTotals {
                    name,
                    ..totalled.totals
                });
            }
            Err(refusals) => {
                definitions.push(*definition);
                found.refused.push((owner.raw(), refusals));
            }
        }
    }
    if definitions == whole.definitions {
        return found;
    }
    for (before, after) in &copies {
        observer(ast, *before, *after);
        if let Some(test) = rules.tests.get(before) {
            found.tests.insert(*after, *test);
        }
    }
    found.uses = moved_uses(ast, &definitions, uses, &copies);
    let mut node = whole;
    node.definitions = definitions;
    found.script = ast.push(node);
    found
}
