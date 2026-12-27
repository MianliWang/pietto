//! The GROUP BY of a query with `rollup`, `cube` or `grouping sets`, before the query is split: its
//! forms written out as one list of sets over distinct keys, and each flag that is the same in every
//! set as that constant.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use pietto_ast::ast_nodes::{
    GroupByClause, GroupByItem, GroupingSet, GroupingSets, GroupingSetsKind, LiteralExpr,
    LiteralValue, NamedWindowReference, WindowFrameUnit,
};
use pyvalue::PyInt;

use super::*;
use crate::semantic::aggregates::{COUNT_AGGREGATE_NAME, simple_callee};
use crate::semantic::expressions::expression_text;
use crate::semantic::generators::{argument_behind, is_argument_let};
use crate::semantic::group_by::{
    _duplicate_group_key_diagnostic, _pure_grouped_output_deferred_diagnostic,
};
use crate::semantic::grouping_sets::{
    Item, MOST_SETS, Refusal, expanded, is_flag, keys_of_every_set, listed, name_of, written_items,
    written_name,
};
use crate::semantic::known_values::Known;
use crate::semantic::window_semantics::{
    _local_component_kinds, _named_window_resolution_order, NamedWindowComponentKind,
};

/// The longest GROUP BY that a message repeats.
const SHOWN: usize = 90;

/// A read of the groups, by its node.
struct GroupRead {
    call: Id<CallExpr>,
    /// Where it stands before the groups are there, and what to do.
    misplaced: Option<(String, &'static str)>,
}

/// The distinct keys of a GROUP BY.
struct Keys {
    /// Each as the clause writes it first.
    items: Vec<Id<GroupByItem>>,
    /// Its field, or the name of the `let` that computes it.
    fields: Vec<String>,
    names: Vec<String>,
}

/// `owner`, a table or query, with its GROUP BY and what reads the groups as the module says, and
/// the errors in them; `None` where it stays as written. `reads` gains each `any(...)` and JOIN that
/// held a flag with its copy.
pub fn written_out(
    ast: &mut Ast,
    owner: NodeId,
    rules: &StageRules<'_>,
    reads: &mut Vec<(NodeId, NodeId)>,
) -> Option<(NodeId, Vec<Arc<Diagnostic>>)> {
    let body = body_of(ast, owner)?;
    let mut query = Query::read(ast, &body, rules);
    let flags = query.group_reads(ast, &body);
    let clause = body.group_by_clause;
    let forms = clause.is_some_and(|clause| !ast.get(clause).grouping_sets.is_empty());
    if flags.is_empty() && !forms {
        return None;
    }
    let mut errors = Vec::new();
    // Two computed keys of one value are found by it, also in sets that the author lists: which key a
    // reader takes by its name alone is a question of the split. That reports what no `let` can hold.
    query.sets = false;
    _ = query.expand_lets(ast);
    let query = query;
    let mut keys = Keys {
        items: Vec::new(),
        fields: Vec::new(),
        names: Vec::new(),
    };
    let mut sets = Vec::new();
    if let Some(clause) = clause {
        let (forms, items): (Vec<_>, Vec<_>) = (query
            .group_items(ast, clause, &mut keys, &mut errors)
            .into_iter())
        .unzip();
        if errors.is_empty() {
            match expanded(&items) {
                Ok(found) => sets = found,
                Err(refusal) => {
                    errors.push(refused(ast, clause, (&items, &forms), &keys, refusal));
                }
            }
        }
        let aggregates = query.aggregates(ast, &body);
        if matches!(&sets[..], [only] if only.is_empty()) && !aggregates {
            let definition = TableDefOrQueryDef::of(Definition::of(ast, owner)?)?;
            errors.push(_pure_grouped_output_deferred_diagnostic(ast, &definition));
        }
        // PIE-S2320 is the error of a query without an aggregate.
        if sets.len() < 2 || !aggregates {
            let none = matches!(&sets[..], [only] if only.is_empty());
            sets = Vec::new();
            if none {
                keys.items.clear();
            }
        }
    }
    let mut new: HashMap<NodeId, NodeId> = HashMap::new();
    // Each constant with the flag that it stands for.
    let mut constants = HashMap::new();
    for flag in flags {
        let value = match query.flag(ast, &flag, &keys, &sets) {
            Ok(None) => continue,
            Ok(Some(value)) => value,
            Err(error) => {
                errors.push(error);
                constant(ast, flag.call)
            }
        };
        // An inlined parameter can give the literal a new node. Index the one rewrite uses.
        let replacement = with_contracts(ast, flag.call.raw(), value.raw());
        if matches!(value, Expr::LiteralExpr(_)) {
            constants.insert(replacement, flag.call.raw());
        }
        new.insert(flag.call.raw(), replacement);
    }
    let empty = keys.items.is_empty();
    if let Some(clause) = clause.filter(|_| forms && !empty) {
        let node = ast.get(clause).clone();
        // An error of the sets stands at the first form of the author.
        let at = (node.grouping_sets.first()).map_or(&node.span, |form| &ast.get(*form).span);
        let grouping_sets = grouping_sets(ast, &at.clone(), &sets);
        let new_clause = ast.push(GroupByClause {
            items: keys.items,
            grouping_sets,
            ..node
        });
        new.insert(clause.raw(), new_clause.raw());
    }
    let mut value = |_: &mut Ast, node| Ok(new.get(&node).copied());
    let changed = rewrite(ast, owner, &mut value, Some(&mut *reads));
    let changed =
        changed.and_then(|owner| without_constant_keys(ast, owner, rules, &constants, reads));
    let owner = match changed {
        Ok(owner) if forms && empty => {
            let mut body = body_of(ast, owner)?;
            body.group_by_clause = None;
            with_reads(ast, owner, body)
        }
        Ok(owner) => owner,
        Err(error) => {
            errors.push(error);
            owner
        }
    };
    Some((owner, errors))
}

/// Whether the key `value` of a window holds a flag that no row totals: [`without_constant_keys`] left
/// it for checking or because the window needs it. SQL takes it as a column of the query below.
pub(super) fn is_constant_flag(ast: &Ast, value: Expr) -> bool {
    let nodes = _tree_nodes(ast, value.raw()).into_iter();
    nodes
        .filter_map(|node| Expr::of(ast, node))
        .any(|value| matches!(value, Expr::LiteralExpr(_)) && is_flag(ast, as_written(ast, value)))
}

/// `owner` without the keys of its windows and of its `order by` that hold one of `constants`, the
/// flags that no row totals, and nothing of a group: SQL takes no constant there, and one tells no rows
/// apart. A window that needs a key and has no other keeps the first.
fn without_constant_keys(
    ast: &mut Ast,
    owner: NodeId,
    rules: &StageRules<'_>,
    constants: &HashMap<NodeId, NodeId>,
    reads: &mut Vec<(NodeId, NodeId)>,
) -> Lowered<NodeId> {
    let Some(mut body) = body_of(ast, owner).filter(|_| !constants.is_empty()) else {
        return Ok(owner);
    };
    let query = Query::read(ast, &body, rules);
    let always: HashSet<_> = body
        .group_by_clause
        .into_iter()
        .flat_map(|id| keys_of_every_set(ast, id))
        .filter_map(|item| match ast.get(item).key {
            NameOrDotted::NameExpr(id) => Some(ast.get(id).name.clone()),
            _ => None,
        })
        .collect();
    // A literal let that some set omits still varies by group. Keep the flag's origin so the
    // window reads the whole expression as a column after grouping, even in that case.
    let held = |ast: &Ast, key: Expr, ordered: bool| {
        let output = match key {
            Expr::NameExpr(id) if ordered || !query.known(&ast.get(id).name) => {
                query.output(&ast.get(id).name)
            }
            _ => None,
        };
        let value = output.map_or(key, |output| output.value);
        if query.reads_row(ast, value) {
            return (false, Vec::new());
        }
        let nodes = _tree_nodes(ast, value.raw()).into_iter();
        let flags: Vec<_> = nodes
            .filter_map(|node| Some((node, *constants.get(&node)?)))
            .collect();
        let constant = !flags.is_empty()
            && leaves(ast, value).all(|leaf| {
                !matches!(leaf, Expr::NameExpr(id) if query.keys.contains(&ast.get(id).name)
                && !always.contains(&ast.get(id).name))
            });
        (constant, flags)
    };
    // A bare flag has been checked, and a selected name is checked at its definition.
    // An expression around a flag still needs checking in its own scope.
    let bare = |ast: &Ast, key: Expr| {
        matches!(key, Expr::LiteralExpr(_) | Expr::NameExpr(_))
            && ast.inlined_arguments(key).is_empty()
    };
    if let Some(clause) = body.order_by_clause {
        let mut node = ast.get(clause).clone();
        (node.items).retain(|item| {
            let key = ast.get(*item).expression;
            !bare(ast, key) || !held(ast, key, true).0
        });
        if node.items.len() < ast.get(clause).items.len() {
            body.order_by_clause = (!node.items.is_empty()).then(|| ast.push(node));
        }
    }
    // Leave invalid inheritance intact for named-window resolution, even in unused declarations.
    let keep = required_keys(ast, &body, &query, |key| held(ast, key, false).0);
    let owner = with_reads(ast, owner, body);
    let mut spec = |ast: &mut Ast, node| {
        let Some(spec) = ast.cast::<WindowSpec>(node) else {
            return Ok(None);
        };
        let mut node = ast.get(spec).clone();
        let keys = node.partition_by.len() + node.order_by.len();
        let stays = |ast: &mut Ast, key: Expr| {
            let (constant, flags) = held(ast, key, false);
            if constant && bare(ast, key) && keep.as_ref().is_some_and(|keys| !keys.contains(&key))
            {
                return false;
            }
            for (value, flag) in flags {
                ast.note_written(value, flag);
            }
            true
        };
        (node.partition_by).retain(|key| stays(ast, *key));
        (node.order_by).retain(|item| stays(ast, ast.get(*item).expression));
        let kept = node.partition_by.len() + node.order_by.len() == keys;
        Ok((!kept).then(|| ast.push(node).raw()))
    };
    rewrite(ast, owner, &mut spec, Some(reads))
}

/// The declaration or use that supplies each component. Even a long chain contributes at most three.
type Components = BTreeMap<NamedWindowComponentKind, Id<WindowSpec>>;

/// Resolve shared bases once, in the same order as the namespace check. On a missing or ambiguous
/// name, cycle or repeated component, no key can safely be removed.
fn required_keys(
    ast: &Ast,
    body: &SelectBody,
    query: &Query<'_>,
    constant: impl Fn(Expr) -> bool,
) -> Option<HashSet<Expr>> {
    let named: IndexMap<_, _> = body
        .named_windows
        .iter()
        .map(|id| (ast.get(*id).name.clone(), *id))
        .collect();
    if named.len() != body.named_windows.len()
        || named.values().any(|id| {
            ast.get(*id)
                .base
                .is_some_and(|base| !named.contains_key(&ast.get(base).name))
        })
    {
        return None;
    }
    let order = _named_window_resolution_order(ast, &named);
    if order.len() != named.len() {
        return None;
    }
    let mut resolved = HashMap::new();
    for name in &order {
        let node = ast.get(*named.get(name)?);
        let parts = components(ast, &resolved, node.base, node.spec)?;
        resolved.insert(name.as_str(), parts);
    }
    let mut keep = HashSet::new();
    for id in &query.windows {
        let window = ast.get(*id);
        let parts = components(ast, &resolved, window.base, Some(window.spec))?;
        needed_keys(ast, &parts, window, query.rules, &mut keep, &constant);
    }
    Some(keep)
}

fn components(
    ast: &Ast,
    resolved: &HashMap<&str, Components>,
    base: Option<Id<NamedWindowReference>>,
    spec: Option<Id<WindowSpec>>,
) -> Option<Components> {
    let mut parts = match base {
        Some(base) => resolved.get(ast.get(base).name.as_str())?.clone(),
        None => Components::new(),
    };
    if let Some(spec) = spec {
        for kind in _local_component_kinds(ast, Some(spec)) {
            if parts.insert(kind, spec).is_some() {
                return None;
            }
        }
    }
    Some(parts)
}

/// The keys of which `window` needs one, in its own clause or in a named window that it reads: an order
/// for a ranking and for a frame that counts the values of the order, and any key for the `count()` of a
/// project.
fn needed_keys(
    ast: &Ast,
    parts: &Components,
    window: &WindowExpr,
    rules: &StageRules<'_>,
    keep: &mut HashSet<Expr>,
    constant: impl Fn(Expr) -> bool,
) {
    use NamedWindowComponentKind::{Frame, Order, Partition};

    let spec = |kind| parts.get(&kind).map(|id| ast.get(*id));
    let orders = spec(Order).into_iter().flat_map(|spec| &spec.order_by);
    let mut keys: Vec<Expr> = orders.map(|item| ast.get(*item).expression).collect();
    let name = window.identity.name.as_str();
    let frame = spec(Frame).map(|spec| ast.get(spec.frame));
    // RANGE with an offset requires exactly one order key. Preserve the authored arity.
    if frame.is_some_and(|frame| {
        let mut bounds = frame.start.iter().chain(&frame.end);
        frame.unit == Some(WindowFrameUnit::Range)
            && bounds.any(|bound| ast.get(*bound).offset.is_some())
    }) {
        keep.extend(keys);
        return;
    }
    let groups = frame.is_some_and(|frame| frame.unit == Some(WindowFrameUnit::Groups));
    if _WINDOW_AGGREGATE_NAMES.contains(&name) && !groups {
        let bare = name == COUNT_AGGREGATE_NAME && ast.get(window.call).arguments.is_empty();
        if !(rules.project && bare) {
            return;
        }
        if let Some(spec) = spec(Partition) {
            keys.extend(&spec.partition_by);
        }
    }
    if let Some(first) = keys.first()
        && keys.iter().copied().all(constant)
    {
        keep.insert(*first);
    }
}

pub(crate) fn grouping_sets(
    ast: &mut Ast,
    span: &Span,
    sets: &[Vec<usize>],
) -> Vec<Id<GroupingSets>> {
    if sets.is_empty() {
        return Vec::new();
    }
    let sets = (sets.iter())
        .map(|set| {
            let keys = set.iter().filter_map(|key| i64::try_from(*key).ok());
            let keys = keys.collect();
            ast.push(GroupingSet {
                span: span.clone(),
                keys,
            })
        })
        .collect();
    vec![ast.push(GroupingSets {
        span: span.clone(),
        kind: GroupingSetsKind::Sets,
        sets,
    })]
}

/// The value of the flag `call` where no row totals a key.
fn constant(ast: &mut Ast, call: Id<CallExpr>) -> Expr {
    let value = if simple_callee(ast, call) == Some("grouping") {
        LiteralValue::Bool(false)
    } else {
        LiteralValue::Int(PyInt::from(0))
    };
    let span = ast.get(call).span.clone();
    Expr::LiteralExpr(ast.push(LiteralExpr { span, value }))
}

fn error(span: &Span, code: &str, message: String) -> Arc<Diagnostic> {
    Arc::new(diagnostic(span, code, Severity::Error, message, None))
}

impl Query<'_> {
    /// The flags of the query.
    fn group_reads(&self, ast: &Ast, body: &SelectBody) -> Vec<GroupRead> {
        const AFTER: &str = "a flag exists only after grouping; test it in `having`";
        const SELECT: &str = "a flag exists only after grouping; write it in `select`";
        let before = |clause: &str, hint| Some((clause.to_owned(), hint));
        let mut pending: Vec<(NodeId, Option<(String, &'static str)>)> = Vec::new();
        pending.extend((body.select_items.iter()).map(|item| (item.raw(), None)));
        for clause in [
            body.satisfying_clause.map(Id::raw),
            body.qualify_clause.map(Id::raw),
            body.order_by_clause.map(Id::raw),
        ] {
            pending.extend(clause.map(|clause| (clause, None)));
        }
        pending.extend((body.named_windows.iter()).map(|window| (window.raw(), None)));
        pending.extend((body.where_clause).map(|clause| (clause.raw(), before("`where`", AFTER))));
        let joins = body.join_clauses.iter().map(|join| join.raw());
        let joins = joins.chain(body.join_filters.iter().map(|join| join.raw()));
        pending.extend(joins.map(|join| (join, before("the `on` of a JOIN", AFTER))));
        // An argument that a project put in a `let` stands where that is read.
        let lets = body
            .let_clause
            .iter()
            .flat_map(|clause| &ast.get(*clause).bindings);
        let lets = lets
            .filter(|item| !is_argument_let(ast, **item))
            .map(|item| item.raw());
        let lets = lets.chain(body.naming_declarations.iter().map(|item| item.raw()));
        pending.extend(lets.map(|clause| (clause, before("a `let`", SELECT))));
        // From the first to the last.
        pending.reverse();
        let mut flags = Vec::new();
        while let Some((node, misplaced)) = pending.pop() {
            let node = argument_behind(ast, node).unwrap_or(node);
            if let Some(window) = ast.cast::<WindowExpr>(node) {
                let window = ast.get(window);
                let read = ast.get(window.call).arguments.iter().map(|item| item.raw());
                let read = read.chain([window.spec.raw()]);
                pending.extend(read.map(|node| (node, misplaced.clone())));
                continue;
            }
            let mut inside = misplaced;
            if let Some(value) = Expr::of(ast, node) {
                if let Expr::CallExpr(call) = value
                    && is_flag(ast, value)
                {
                    flags.push(GroupRead {
                        call,
                        misplaced: inside,
                    });
                    continue;
                }
                if is_semantic_aggregate_call(ast, value) {
                    inside = inside.or_else(|| {
                        let name = match value {
                            Expr::CallExpr(call) => callee_name(ast, call),
                            _ => String::new(),
                        };
                        before(
                            &format!("the argument of `{name}(...)`"),
                            "a flag exists only after grouping, and an aggregate reads the rows \
                             before it; write the flag beside the aggregate",
                        )
                    });
                } else if is_leaf(ast, value) {
                    inside = inside.or_else(|| {
                        before(
                            "a read of another relation",
                            "select the flag under a name, and read that in a later query",
                        )
                    });
                }
            }
            let children = _children(ast, node).into_iter().rev();
            pending.extend(children.map(|child| (child, inside.clone())));
        }
        flags
    }

    /// The items of `clause` over its distinct keys, which go to `keys`, each with its form.
    fn group_items(
        &self,
        ast: &Ast,
        clause: Id<GroupByClause>,
        keys: &mut Keys,
        errors: &mut Vec<Arc<Diagnostic>>,
    ) -> Vec<(Option<Id<GroupingSets>>, Item)> {
        let node = ast.get(clause);
        let mut places = Vec::new();
        // Another name for a field is the field. Another name for a computed value is another key,
        // which no target tells from the first one in every set; a plain GROUP BY takes both.
        let mut renamed = BTreeSet::new();
        for (at, item) in node.items.iter().enumerate() {
            let key = key_expression(ast, *item);
            let field = self.key_identity(ast, key);
            let mut place = (keys.fields.iter()).position(|known| *known == field);
            let of_name = |own: &Id<GroupByItem>| {
                name_of(ast, key) == name_of(ast, key_expression(ast, *own))
            };
            if let Some(first) = place
                && self.field(ast, key).is_none()
                && !of_name(&keys.items[first])
            {
                renamed.insert(at);
                if !node.grouping_sets.is_empty() {
                    errors.push(repeated_key(ast, *item));
                    // A file checks the refused query further, and that groups by this name too.
                    place = keys.items.iter().position(of_name);
                }
            }
            places.push(place.unwrap_or_else(|| {
                keys.items.push(*item);
                keys.names.push(written_name(ast, key));
                keys.fields.push(field);
                keys.items.len() - 1
            }));
        }
        let written = written_items(ast, clause, &places);
        let repeated = written.repeated.iter().filter(|at| !renamed.contains(at));
        errors.extend(repeated.map(|at| repeated_key(ast, node.items[*at])));
        let form =
            |form: Option<usize>| form.and_then(|form| node.grouping_sets.get(form).copied());
        (written
            .items
            .into_iter()
            .map(|(own, item)| (form(own), item)))
        .collect()
    }

    fn key_identity(&self, ast: &Ast, key: Expr) -> String {
        self.field(ast, key).unwrap_or_else(|| {
            let name = name_of(ast, key);
            let own = self.key_values.iter().find(|(_, known)| *known == name);
            let first = own
                .and_then(|(value, _)| (self.key_values.iter()).find(|(other, _)| other == value));
            first.map_or(name, |(_, first)| first.clone())
        })
    }

    /// What stands for a flag: the constant that it is in every one of `sets`, or its call over the
    /// keys as the GROUP BY writes them; `None` where typing says what is wrong with a name in it.
    fn flag(
        &self,
        ast: &mut Ast,
        flag: &GroupRead,
        keys: &Keys,
        sets: &[Vec<usize>],
    ) -> Lowered<Option<Expr>> {
        let node = ast.get(flag.call).clone();
        let text = expression_text(ast, Expr::CallExpr(flag.call), None)
            .unwrap_or_else(|| format!("{}(...)", callee_name(ast, flag.call)));
        let refused = |message: String| Err(error(&node.span, "PIE-S2117", message));
        if node
            .arguments
            .iter()
            .any(|key| self.reads_nothing(ast, *key))
        {
            return Ok(None);
        }
        if let Some((place, hint)) = &flag.misplaced {
            return refused(format!("`{text}` in {place}: {hint}"));
        }
        if keys.fields.is_empty() {
            return refused(format!(
                "`{text}` without a GROUP BY key: a flag says whether a row totals a key that \
                 `group by` lists"
            ));
        }
        let (mut arguments, mut totalled) = (Vec::new(), false);
        for key in &node.arguments {
            // A def returning its argument is still a call, not a GROUP BY key.
            let named = matches!(key, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                && ast.inlined_arguments(*key).is_empty();
            let field = named.then(|| self.key_identity(ast, *key));
            let place = field.and_then(|field| keys.fields.iter().position(|own| *own == field));
            let Some(place) = place else {
                let key = expression_text(ast, *key, None);
                let key = key.map_or_else(|| "its argument".to_owned(), |key| format!("`{key}`"));
                return refused(format!(
                    "`{text}`: {key} is not a GROUP BY key of this query; pass a key that \
                     `group by` lists"
                ));
            };
            totalled |= sets.iter().any(|set| !set.contains(&place));
            let own = key_expression(ast, keys.items[place]);
            arguments.push(placed(ast, own, *key));
        }
        if !totalled {
            return Ok(Some(constant(ast, flag.call)));
        }
        let call = ast.push(CallExpr { arguments, ..node });
        Ok(Some(Expr::CallExpr(call)))
    }

    /// Whether `value` names nothing that the query knows.
    fn reads_nothing(&self, ast: &Ast, value: Expr) -> bool {
        let inputs = self.rules.inputs;
        if inputs.iter().any(|input| input.fields.is_empty()) {
            return false;
        }
        match value {
            Expr::NameExpr(id) => !self.known(&ast.get(id).name),
            Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
                [binding, field] => !(inputs.iter())
                    .any(|input| input.binding == *binding && input.fields.contains(field)),
                _ => true,
            },
            _ => false,
        }
    }
}

fn key_expression(ast: &Ast, item: Id<GroupByItem>) -> Expr {
    match ast.get(item).key {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

/// The name `own` in the place of `read`.
fn placed(ast: &mut Ast, own: Expr, read: Expr) -> Expr {
    let at = span(ast, read.raw()).clone();
    match own {
        Expr::NameExpr(id) => {
            let mut node = ast.get(id).clone();
            node.span = at;
            Expr::NameExpr(ast.push(node))
        }
        Expr::DottedNameExpr(id) => {
            let mut node = ast.get(id).clone();
            node.span = at;
            Expr::DottedNameExpr(ast.push(node))
        }
        other => other,
    }
}

fn repeated_key(ast: &Ast, item: Id<GroupByItem>) -> Arc<Diagnostic> {
    let key = match ast.get(item).key {
        NameOrDotted::NameExpr(id) => Field::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Field::DottedNameExpr(id),
    };
    _duplicate_group_key_diagnostic(ast, &key)
}

fn word(item: &Item) -> &'static str {
    match item {
        Item::Key(_) => "",
        Item::Rollup(_) => "rollup",
        Item::Cube(_) => "cube",
        Item::Sets(_) => "grouping sets",
    }
}

fn item_text(item: &Item, names: &[String]) -> String {
    let list = |keys: &Vec<usize>| listed(&[keys], names);
    match item {
        Item::Key(key) => names.get(*key).cloned().unwrap_or_default(),
        Item::Rollup(keys) | Item::Cube(keys) => format!("{}{}", word(item), list(keys)),
        Item::Sets(sets) => format!(
            "grouping sets({})",
            sets.iter().map(list).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Why `items`, those of `clause`, give no sets.
fn refused(
    ast: &Ast,
    clause: Id<GroupByClause>,
    (items, places): (&[Item], &[Option<Id<GroupingSets>>]),
    keys: &Keys,
    refusal: Refusal,
) -> Arc<Diagnostic> {
    let node = ast.get(clause);
    // The first item with which the refusal stands.
    let at = (1..=items.len())
        .find(|count| matches!(expanded(&items[..*count]), Err(found) if found == refusal))
        .map_or(0, |count| count - 1);
    let place = |at: usize| places.get(at).copied().flatten();
    match refusal {
        Refusal::TooMany(count) => {
            let sets = count.map_or_else(|| "more than 2^63".to_owned(), |count| count.to_string());
            let most = format!("at most {MOST_SETS} run on every target");
            let alone = (0..items.len())
                .find(|at| matches!(expanded(&items[*at..=*at]), Err(Refusal::TooMany(_))));
            let Some(at) = alone else {
                return error(
                    &node.span,
                    "PIE-S2394",
                    format!(
                        "The items of `group by` multiply to {sets} grouping sets: {most}; list \
                         the sets you need with `grouping sets(...)`"
                    ),
                );
            };
            let span = place(at).map_or(&node.span, |form| &ast.get(form).span);
            let own = match expanded(&items[at..=at]) {
                Err(Refusal::TooMany(Some(count))) => count.to_string(),
                _ => "more than 2^63".to_owned(),
            };
            let message = match &items[at] {
                Item::Rollup(keys) | Item::Cube(keys) => format!(
                    "`{}(...)` of {} keys expands to {own} grouping sets: {most}; list the sets \
                     you need with `grouping sets(...)`",
                    word(&items[at]),
                    keys.len(),
                ),
                _ => format!("`grouping sets(...)` lists {own} grouping sets: {most}"),
            };
            error(span, "PIE-S2394", message)
        }
        Refusal::Repeated(set) => {
            let text: Vec<String> =
                (items.iter().map(|item| item_text(item, &keys.names))).collect();
            let text = format!("group by {}", text.join(", "));
            let text = if text.len() > SHOWN {
                "group by"
            } else {
                &text
            };
            let form = items.get(at).map(word).filter(|word| !word.is_empty());
            let within = |key: &usize| match items.get(at) {
                Some(Item::Rollup(own) | Item::Cube(own)) => own.contains(key),
                Some(Item::Sets(own)) => own.iter().any(|own| own.contains(key)),
                _ => false,
            };
            let plain = (items.iter().take(at)).find_map(|item| match item {
                Item::Key(key) if within(key) => keys.names.get(*key),
                _ => None,
            });
            let way = match (plain, form) {
                (Some(key), Some(form)) => {
                    format!("drop {key} before `{form}` or list the sets with `grouping sets(...)`")
                }
                _ => "list each set once with `grouping sets(...)`".to_owned(),
            };
            let span = place(at).map_or(&node.span, |form| &ast.get(form).span);
            error(
                span,
                "PIE-S2317",
                format!(
                    "`{text}` gives the grouping set {} twice, which would return its rows twice; \
                     {way}",
                    listed(&[&set], &keys.names),
                ),
            )
        }
    }
}

/// What the columns of relations are, by the names under which a query reads them.
pub type Kinds = HashMap<String, Arc<IndexMap<String, Known>>>;

/// The bindings of the inputs of `body`, each with its relation.
#[must_use]
pub fn inputs_of(ast: &Ast, body: &SelectBody) -> Vec<(String, String)> {
    let first = match body.from_clause {
        SelectFrom::FromClause(from) => Some(ast.get(from)),
        SelectFrom::TableFunctionFromClause(_) => None,
    };
    let first = first.map(|from| {
        let binding = from.binding_name.as_ref().unwrap_or(&from.source_name);
        (binding.clone(), from.source_name.clone())
    });
    let joined = (body.join_clauses.iter()).map(|join| {
        let join = ast.get(*join);
        (
            join.target_binding_name.clone(),
            join.target_relation_name.clone(),
        )
    });
    first.into_iter().chain(joined).collect()
}
