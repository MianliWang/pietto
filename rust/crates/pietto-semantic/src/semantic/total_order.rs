//! Whether rows that tie on an order can change a result: one rule for files and projects.
//!
//! The rows of a relation are fields and rules of the form "rows that agree on these fields
//! agree on those". An order is total where its keys lead by such rules to the whole row. Where
//! they do not, the rows that tie must agree on every value that the result reads.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

/// `definition.<field>` of a `TableDef` or `QueryDef`.
macro_rules! of_definition {
    ($ast:expr, $definition:expr, |$node:ident| $value:expr) => {
        match $definition {
            TableDefOrQueryDef::TableDef(id) => {
                let $node = $ast.get(id);
                $value
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let $node = $ast.get(id);
                $value
            }
        }
    };
}

pub mod computed;
pub mod once;
pub mod repeated;
mod rewritten;

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, AuthoredWindowFrame, AuthoredWindowFrameExclusion,
    AuthoredWindowFrameKind, BinaryExpr, CallExpr, CapturedFieldExpr, Definition, Expr, FromClause,
    Id, LimitClause, LiteralValue, NameOrDotted, NamedWindowDeclaration, NodeId, NullOrder,
    Nullability, OrderByClause, OrderItem, SetOperationKind, SetOperationQuantifier, ShapeDef,
    SourceDef, TypeDef, TypeExpr, WindowExpr, WindowFrameBound, WindowFrameBoundKind,
    WindowFrameUnit,
};
use pietto_ast::syntax_admission::EDGE_KEY;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use self::computed::{ComputedKeys, MergedKey};
use crate::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use crate::semantic::aggregates::{
    STRING_AGGREGATE_NAME, child_expressions, semantic_aggregate_call_name,
};
use crate::semantic::analyzer::_within;
use crate::semantic::data_rules::zero_width;
use crate::semantic::decimal_types::Digits;
use crate::semantic::expressions::{_type_expression_text, as_written, expression_text};
use crate::semantic::grouping_sets::{GroupKeys, is_flag, keys_of_groups, sets_of};
use crate::semantic::join_fanout::{_and_list, _and_tree, _output_name, keeps_key_distinctions};
use crate::semantic::model::{
    EffectiveNullability, RelationJoinsInfo, ResolvedType, RowSchema, SemanticModel, TypeKind,
};
use crate::semantic::model_members::is_hidden_query;
use crate::semantic::modern_inputs::INLINE_WINDOW_KEY;
use crate::semantic::null_warnings::where_not_none_reads;
use crate::semantic::premises::SourceKey;
use crate::semantic::relation_limits::resolved_limit;
use crate::semantic::set_operations::SetSources;
use crate::semantic::source_connectors::{_callee_name, FILE_VALUES};
use crate::semantic::window_stages::is_window_stage;

/// What a rule gives where the rows that agree are one row.
const ROW: &str = "*";

/// The most names that a message lists: a key may have hundreds of fields.
const LISTED: usize = 8;

/// What a message says of an order that has ties in more than one window.
const OTHERS: &str = "; every column that the query reads is not enough, as each of its tied \
                      windows may take those rows in its own order";

/// The most keys of a relation that are also told by the other names of their fields.
const KEY_NAMES: usize = 64;

/// One field of a relation's rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowFieldFact {
    pub may_be_none: bool,
    /// The name of its builtin type, if known.
    pub type_name: Option<String>,
    /// Those of a Decimal, if known.
    pub digits: Digits,
}

impl RowFieldFact {
    fn orderable(&self) -> bool {
        !matches!(self.type_name.as_deref(), Some("Bytes" | "Json"))
    }
}

/// Rows that agree on each field of `given` agree on each of `agreed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowRule {
    pub given: Vec<String>,
    /// One list where several keys lead to the same fields, so that a closure reads it once.
    pub agreed: Arc<Vec<String>>,
    /// Says nothing of rows with None in a field of `given`, as a declared `unique(...)`, nor of
    /// those that have no row of an input in it.
    pub not_none: bool,
    /// The declared keys it rests on.
    pub relied: Vec<SourceKey>,
}

impl RowRule {
    /// A conditional projection gives a field's value only where that projection is present.
    fn conditional(given: String, field: String) -> Self {
        Self {
            given: vec![given],
            agreed: Arc::new(vec![field]),
            not_none: true,
            relied: Vec::new(),
        }
    }

    /// Rows that agree on `given` are one row.
    #[must_use]
    pub fn key(given: Vec<String>, not_none: bool, relied: Vec<SourceKey>) -> Self {
        Self {
            given,
            agreed: Arc::new(vec![ROW.to_owned()]),
            not_none,
            relied,
        }
    }

    #[must_use]
    pub fn is_key(&self) -> bool {
        self.agreed.iter().any(|name| name == ROW)
    }
}

/// The rows of a relation; of JOIN inputs, with fields named `binding.field`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowFacts {
    pub fields: IndexMap<String, RowFieldFact>,
    /// Whether it may have other fields, as a source without a shape.
    pub open: bool,
    pub rules: Vec<RowRule>,
    /// The most rows it can have, if known.
    pub at_most: Option<i64>,
    /// The fields that a `let` captures, as `binding.field` of the JOIN that reads it: all that is
    /// said of its rows holds among those of one outer row.
    pub outer: BTreeSet<String>,
    /// The fields that are None in every row.
    pub nulls: BTreeSet<String>,
    /// Fields a filter has proved present, even when their declared type allows None.
    pub present: HashSet<String>,
    /// Which fields are required when their input of an outer JOIN is present.
    pub optional: Option<Arc<OptionalInputs>>,
    /// The keys of the detail rows alone, before any subtotal can compete with them.
    pub details: Option<Arc<GroupDetails>>,
    /// Where the first field is present, it has the value of the second.
    pub if_present: IndexMap<String, String>,
    /// The individual inputs of a projected JOIN, for order proofs. Their row names
    /// are private to the proof and cannot appear in a key of the visible fields.
    pub input_keys: Option<Arc<Vec<RowRule>>>,
    /// The keys that several inputs of a JOIN have together.
    pub merged: Vec<MergedKey>,
    /// Whether a project reads a SQLite source in it.
    pub sqlite: bool,
    /// What the author wrote for each field of a private relation of a window split.
    pub written: HashMap<String, String>,
    /// The GROUP BY keys of a private relation over groups, as the author wrote them, each with the
    /// field that holds it.
    pub groups: Vec<(String, Option<String>)>,
}

impl RowFacts {
    fn is_present(&self, name: &str) -> bool {
        self.present.contains(name)
            || self
                .fields
                .get(name)
                .is_some_and(|field| !field.may_be_none)
    }

    /// The same rows, of which there are `at_most` at most.
    #[must_use]
    pub fn at_most(mut self, at_most: Option<i64>) -> Self {
        if at_most.is_some_and(|most| most <= 1) {
            self.input_keys = None;
            self.rules.retain(|rule| !rule.is_key());
            self.rules
                .insert(0, RowRule::key(Vec::new(), false, Vec::new()));
        }
        self.at_most = at_most;
        self
    }
}

/// A GROUP BY with one set of all its keys. A reader must exclude every
/// other set before it can use a source key to identify a detail row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDetails {
    others: Arc<Vec<Vec<usize>>>,
    fields: HashMap<String, usize>,
    flags: HashMap<String, Vec<usize>>,
    /// Each copy gives one private group position, conditionals only when
    /// present. Copies share the key proof without forming products of aliases.
    columns: IndexMap<String, RowRule>,
    /// Copies of one conditional value share a slot within this projection.
    /// Different masks of the same group position have separate slots.
    masks: HashMap<String, usize>,
    present: HashSet<String>,
    optional: Option<Arc<OptionalInputs>>,
    rules: Arc<Vec<RowRule>>,
}

impl GroupDetails {
    fn column(name: &str, position: &Arc<Vec<String>>, not_none: bool) -> RowRule {
        RowRule {
            given: vec![name.to_owned()],
            agreed: Arc::clone(position),
            not_none,
            relied: Vec::new(),
        }
    }

    /// A non-null test on any copy establishes the fact for its position
    /// even when the next SELECT drops that copy.
    fn observed(&self, reader: &OrderedRelation<'_>) -> HashSet<String> {
        let mut present = self.present.clone();
        for name in &reader.present {
            if let Some(column) = self.columns.get(name) {
                present.extend(column.agreed.iter().cloned());
            }
        }
        present
    }

    fn remaining(&self, reader: &OrderedRelation<'_>) -> impl Iterator<Item = &Vec<usize>> {
        let mut required = HashSet::new();
        for (name, &place) in &self.fields {
            if reader.present.contains(name) {
                required.insert(place);
            }
        }
        for (name, places) in &self.flags {
            if matches!(
                reader.truth.get(name),
                Some(OneValue::Bool(false) | OneValue::Level(0))
            ) {
                required.extend(places.iter().copied());
            }
        }
        // A test on one flag can leave several sets. Each remaining
        // competitor must omit at least one of the required keys.
        self.others.iter().filter(move |set| {
            set.iter().filter(|place| required.contains(*place)).count() == required.len()
        })
    }

    /// The groups of several sets live in a private table. The authored
    /// query reads its columns, as can further projections under new names.
    fn projected<'a>(
        self: &Arc<Self>,
        reader: &OrderedRelation<'_>,
        values: impl Iterator<Item = (&'a String, &'a String, &'a String)> + Clone,
    ) -> Arc<Self> {
        if reader.r#where.is_none()
            && reader.outputs.len() == reader.input.fields.len()
            && values
                .clone()
                .all(|(name, field, atom)| field == atom && name == field)
        {
            return Arc::clone(self);
        }
        let mut columns = IndexMap::new();
        let mut fields = HashMap::new();
        let mut flags = HashMap::new();
        let mut masks = HashMap::new();
        let mut inherited = HashMap::new();
        let mut local = HashMap::new();
        for (name, field, atom) in values {
            let direct = field == atom;
            if let Some(&place) = self.fields.get(field) {
                fields.insert(name.clone(), place);
            }
            if direct && let Some(places) = self.flags.get(field) {
                flags.insert(name.clone(), places.clone());
            }
            if let Some(input) = self.columns.get(field) {
                let column = Self::column(name, &input.agreed, input.not_none || !direct);
                if column.not_none {
                    // Only direct copies inherit a slot. A new condition is
                    // identified by its full expression atom in this SELECT.
                    let slot = if direct && let Some(&slot) = self.masks.get(field) {
                        inherited.entry(slot).or_insert(columns.len())
                    } else {
                        local.entry(atom).or_insert(columns.len())
                    };
                    masks.insert(name.clone(), *slot);
                }
                columns.insert(name.clone(), column);
            }
        }
        let others = if reader.r#where.is_none() {
            Arc::clone(&self.others)
        } else {
            Arc::new(self.remaining(reader).cloned().collect())
        };
        Arc::new(Self {
            others,
            fields,
            flags,
            columns,
            masks,
            present: self.observed(reader),
            optional: self.optional.clone(),
            rules: Arc::clone(&self.rules),
        })
    }
}

/// A non-null field rules out the all-None row that an outer JOIN supplies for
/// one input. Keep that implication separate from equality and uniqueness.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionalInputs {
    /// Each field's input and whether the input guarantees a non-null value for it.
    fields: HashMap<String, (usize, bool)>,
    /// An input may itself contain an outer JOIN. Enclosing inputs come first.
    parents: Vec<Option<usize>>,
}

impl OptionalInputs {
    fn add(&mut self, binding: &str, rows: &RowFacts, extended: bool) {
        let nested = rows.optional.as_deref();
        if !extended && nested.is_none() {
            return;
        }
        let outer = (extended && rows.fields.keys().any(|name| rows.is_present(name))).then(|| {
            let input = self.parents.len();
            self.parents.push(None);
            input
        });
        // Give each read its own inputs, even two reads of the same table.
        let start = self.parents.len();
        if let Some(nested) = nested {
            self.parents.extend(
                nested
                    .parents
                    .iter()
                    .map(|parent| parent.map(|p| start + p).or(outer)),
            );
        }
        for name in rows.fields.keys() {
            let inner = nested.and_then(|inputs| inputs.fields.get(name));
            let member = match inner {
                Some(&(input, required)) if !rows.is_present(name) => {
                    Some((start + input, required))
                }
                _ => outer.map(|input| (input, rows.is_present(name))),
            };
            if let Some(member) = member {
                self.fields.insert(format!("{binding}.{name}"), member);
            }
        }
    }

    fn restore(&self, present: &mut HashSet<String>) {
        if present.is_empty() {
            return;
        }
        let mut matched = vec![false; self.parents.len()];
        for name in present.iter() {
            if let Some(&(input, _)) = self.fields.get(name) {
                matched[input] = true;
            }
        }
        for (input, parent) in self.parents.iter().enumerate().rev() {
            if matched[input]
                && let Some(parent) = parent
            {
                matched[*parent] = true;
            }
        }
        for (name, &(input, required)) in &self.fields {
            if required && matched[input] {
                present.insert(name.clone());
            }
        }
    }

    fn project<'a>(
        &self,
        values: impl Iterator<Item = (&'a String, &'a String, bool)>,
    ) -> Option<Arc<Self>> {
        let mut fields = HashMap::new();
        let mut kept = vec![false; self.parents.len()];
        for (name, original, direct) in values {
            if let Some(&(input, required)) = self.fields.get(original) {
                // A conditional can witness a match, but the match cannot prove its guard.
                kept[input] |= required && direct;
                fields.insert(name.clone(), (input, required && direct));
            }
        }
        if !kept.contains(&true) {
            return None;
        }
        // Bypass inputs with no required field left. This bounds even a chain
        // of nested JOINs by the number of fields the table actually shows.
        let mut parents = Vec::new();
        let mut mapped = Vec::new();
        for (input, parent) in self.parents.iter().enumerate() {
            let parent = parent.and_then(|p| mapped[p]);
            mapped.push(if kept[input] {
                let index = parents.len();
                parents.push(parent);
                Some(index)
            } else {
                parent
            });
        }
        fields.retain(|_, (input, _)| {
            let Some(index) = mapped[*input] else {
                return false;
            };
            *input = index;
            true
        });
        Some(Arc::new(Self { fields, parents }))
    }
}

/// The rows of a source: one key for each `unique(...)` of its shape.
#[must_use]
pub fn source_rows(
    ast: &Ast,
    source: Id<SourceDef>,
    shape: Option<Id<ShapeDef>>,
    fields: IndexMap<String, RowFieldFact>,
) -> RowFacts {
    let keys = shape.map(|shape| ast.get(shape).uniques());
    RowFacts {
        open: shape.is_none(),
        fields,
        rules: (keys.into_iter().flatten())
            .map(|key| RowRule::key(ast.get(key).field_names.clone(), true, vec![(source, key)]))
            .collect(),
        ..RowFacts::default()
    }
}

/// Whether a row of a model's relation reaches one row of a path's target at most, and a row of the
/// target one row of the relation: the declared keys that prove each, `None` where none does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathProofs {
    pub one: Option<Vec<SourceKey>>,
    pub reverse_one: Option<Vec<SourceKey>>,
}

/// The proofs of a path over its relation `from` and target `to`, each a binding and its rows, whose
/// `on` requires the equalities `equal`, says `computed` of computed values and holds the fields
/// `fixed` to a constant, all written `binding.field` ([`RowJoin`]).
#[must_use]
pub fn path_proofs(
    from: (&str, &Arc<RowFacts>),
    to: (&str, &Arc<RowFacts>),
    equal: &[(String, String)],
    computed: &ComputedKeys,
    fixed: &[(String, bool)],
) -> PathProofs {
    let inputs = [
        (from.0.to_owned(), Arc::clone(from.1)),
        (to.0.to_owned(), Arc::clone(to.1)),
    ];
    // Of the rows that match: an INNER JOIN, whatever the path's own JOIN keeps beside them.
    let rows = joined_rows(
        &inputs,
        &[RowJoin {
            kind: AuthoredJoinKind::Inner,
            target: 1,
            equal: equal.to_vec(),
            computed: computed.clone(),
            same: Vec::new(),
            fixed: fixed.to_vec(),
            reads: None,
            on: None,
            asof: false,
            unnests: None,
        }],
    );
    let present = |name: &str| rows.is_present(name);
    let proof = |own: (&str, &Arc<RowFacts>), other: &str| {
        let whole = whole_input(own.0, own.1);
        let closure = close(rows.rules.iter(), present, whole.iter().cloned());
        let reached = row_of(other);
        (closure.knows(&reached)).then(|| closure.relied(vec![reached]))
    };
    PathProofs {
        one: proof(from, to.0),
        reverse_one: proof(to, from.0),
    }
}

/// The declared keys by which a row of the input `from` reaches one row of `to` at most, by the JOIN
/// of either, whatever rows that JOIN keeps beside the matched ones; `None` where no key says so.
#[must_use]
pub fn path_keys(
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
    from: &str,
    to: &str,
) -> Option<Vec<SourceKey>> {
    let rows = |name: &str| {
        Some(
            (inputs.iter().find(|(binding, _)| binding == name)?)
                .1
                .clone(),
        )
    };
    let (source, target) = (rows(from)?, rows(to)?);
    joins.iter().find_map(|join| {
        let (own, _) = inputs.get(join.target)?;
        (own == from || own == to).then_some(())?;
        // The proof leaves out what the condition says of other inputs.
        let of = |name: &String| {
            name.split_once('.')
                .is_some_and(|(row, _)| row == from || row == to)
        };
        let equal: Vec<_> = (join.equal.iter())
            .filter(|(left, right)| of(left) && of(right))
            .cloned()
            .collect();
        let fixed: Vec<_> = (join.fixed.iter())
            .filter(|(name, _)| of(name))
            .cloned()
            .collect();
        let computed = join.computed.of_names(&of);
        path_proofs((from, &source), (to, &target), &equal, &computed, &fixed).one
    })
}

/// The inputs whose row, or its absence, each row of the input `from` decides in the JOIN rows, itself
/// among them.
#[must_use]
pub fn determined(
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
    from: &str,
) -> BTreeSet<String> {
    use AuthoredJoinKind as Kind;
    let Some(place) = inputs.iter().position(|(name, _)| name == from) else {
        return BTreeSet::from([from.to_owned()]);
    };
    let mut decided: BTreeSet<String> = inputs.iter().map(|(name, _)| name.clone()).collect();
    // Of the rows that have one of `from`: `there` are the inputs of which each such row has one.
    let mut there = BTreeSet::from([place]);
    let mut joins = joins.to_vec();
    loop {
        for join in &mut joins {
            let before = there.range(..join.target).next().is_some();
            let target = there.contains(&join.target);
            join.kind = match join.kind {
                Kind::Left if target => Kind::Inner,
                Kind::Right if before => Kind::Inner,
                Kind::Full if before && target => Kind::Inner,
                Kind::Full if target => Kind::Right,
                Kind::Full if before => Kind::Left,
                // `any(...)` keeps the rows that have a match.
                Kind::Semi => Kind::Inner,
                kind => kind,
            };
        }
        let known = there.len();
        let kept = |place: &usize| !joins.iter().any(|join| join.extends(*place));
        there.extend((0..inputs.len()).filter(kept));
        for join in without_none(inputs, &joins, &IndexMap::new()) {
            if join.kind == Kind::Inner && there.contains(&join.target) {
                there.extend(join.filled().filter_map(|name| {
                    let (binding, _) = name.split_once('.')?;
                    inputs.iter().position(|(name, _)| name == binding)
                }));
            }
        }
        if there.len() > known {
            continue;
        }
        let rows = joined_rows(inputs, &joins);
        let known = |absent: &[(String, Arc<RowFacts>)]| {
            let given = [&inputs[place]].into_iter().chain(absent);
            let given = given.flat_map(|(name, rows)| whole_input(name, rows).to_vec());
            let closure = close(rows.rules.iter(), |name| rows.is_present(name), given);
            let names = inputs.iter().map(|(name, _)| name);
            (names.filter(|name| closure.knows(&row_of(name))).cloned()).collect::<BTreeSet<_>>()
        };
        // A row of the input of a RIGHT JOIN has a match, or no input before it.
        let found = known(&[]);
        let open = joins.iter().position(|join| {
            let is_there = join.kind == Kind::Right && there.contains(&join.target);
            is_there && found.contains(&inputs[join.target].0)
        });
        let Some(open) = open else {
            decided.retain(|name| found.contains(name));
            return decided;
        };
        let without = known(&inputs[..joins[open].target]);
        decided.retain(|name| without.contains(name));
        joins[open].kind = Kind::Inner;
    }
}

/// Whether the condition `on` of a JOIN of `from` and `to`, each a binding and its rows, holds a
/// top-level `==` between a field of each, of whatever types.
#[must_use]
pub fn requires_a_match(
    ast: &Ast,
    on: Option<Expr>,
    from: (&str, &RowFacts),
    to: (&str, &RowFacts),
) -> bool {
    let side = |expression: Expr| match expression {
        Expr::NameExpr(id) => Some(!from.1.fields.contains_key(&ast.get(id).name)),
        Expr::DottedNameExpr(id) => match &ast.get(id).parts[..] {
            [binding, _] => (binding == to.0)
                .then_some(true)
                .or((binding == from.0).then_some(false)),
            _ => None,
        },
        _ => None,
    };
    (on.into_iter())
        .flat_map(|on| _and_tree(ast, on))
        .filter_map(|test| equality(ast, test))
        .any(|(left, right)| side(left).zip(side(right)).is_some_and(|(a, b)| a != b))
}

/// The field with which each index begins that `shape` declares over all rows of its table.
pub fn index_leads(ast: &Ast, shape: Id<ShapeDef>) -> impl Iterator<Item = &String> {
    let indexes = ast.get(shape).indexes().into_iter();
    let whole = indexes.filter(|index| ast.get(*index).predicate.is_none());
    whole.filter_map(|index| ast.get(index).field_names.first())
}

/// The name of an input's row beside its fields.
fn row_of(binding: &str) -> String {
    format!("{binding}.")
}

/// The names that stand for one row of an input.
fn whole_input(binding: &str, rows: &RowFacts) -> Arc<Vec<String>> {
    let fields = rows.fields.keys().map(|field| format!("{binding}.{field}"));
    Arc::new(fields.chain([row_of(binding)]).collect())
}

/// Retain how each JOIN input can be identified, followed by the rule requiring
/// every input. A later filter can then establish different keys on each side
/// without multiplying the choices of one input by those of the others.
fn projected_inputs(
    rules: &[RowRule],
    inherited: &[RowRule],
    shown: &IndexMap<String, &String>,
    images: &HashMap<&String, KeyImages<'_>>,
) -> Option<Arc<Vec<RowRule>>> {
    let mut joined = rules.iter().chain(inherited).filter(|rule| {
        rule.is_key() && rule.given.len() > 1 && rule.given.iter().all(|name| name.ends_with('.'))
    });
    let key = joined.next()?;
    if joined.next().is_some() {
        return None;
    }
    let inputs: HashSet<_> = key.given.iter().collect();
    let mut found = Vec::new();
    let mut extra = Vec::new();
    let direct = rules.iter().map(|rule| (rule, false));
    let private = inherited.iter().map(|rule| (rule, true));
    for (rule, private) in direct.chain(private) {
        // The last name in whole_input identifies the input row even if a later
        // projection keeps just its key. Private rules also name nested inputs.
        let Some(row) = rule.agreed.last() else {
            continue;
        };
        if !row.ends_with('.') || (!private && !inputs.contains(row)) {
            continue;
        }
        let nested = private && !rules.is_empty();
        if nested && extra.len() > KEY_NAMES {
            break;
        }
        let proofs = if nested { &mut extra } else { &mut found };
        if private && !rule.given.is_empty() && rule.given.iter().all(|name| name.ends_with('.')) {
            // The link from the inner inputs to their containing row has no
            // visible field to rename. It still requires every inner input.
            proofs.push(rule.clone());
            continue;
        }
        let supply = |given, not_none| RowRule {
            given,
            agreed: Arc::new(vec![row.clone()]),
            not_none,
            relied: rule.relied.clone(),
        };
        if let Some(given) = rule
            .given
            .iter()
            .map(|name| shown.get(name).copied().cloned())
            .collect::<Option<Vec<_>>>()
        {
            proofs.push(supply(given, rule.not_none));
            if found.len() > KEY_NAMES {
                return None;
            }
        } else if !images.is_empty() && extra.len() <= KEY_NAMES {
            // A conditional stands for a hidden field only when it has a value.
            for names in projected_keys(&rule.given, images, false, KEY_NAMES) {
                let given = names.into_iter().map(|name| shown[name].clone()).collect();
                extra.push(supply(given, true));
                if extra.len() > KEY_NAMES {
                    break;
                }
            }
        }
    }
    // Keep all established direct proofs if the additional ones do not fit.
    if found.len() + extra.len() <= KEY_NAMES {
        found.extend(extra);
    }
    let supplied: HashSet<_> = found.iter().filter_map(|rule| rule.agreed.last()).collect();
    if !inputs.is_subset(&supplied) {
        return None;
    }
    found.push(key.clone());
    Some(Arc::new(found))
}

/// The inputs of a relation with their rows, and its JOINs.
pub type JoinedRows = (Vec<(String, Arc<RowFacts>)>, Vec<RowJoin>);

/// One JOIN of a relation.
#[derive(Clone, Debug)]
pub struct RowJoin {
    pub kind: AuthoredJoinKind,
    /// The place of its input among the relation's inputs.
    pub target: usize,
    /// The two fields, as `binding.field`, of each `==` that its condition requires and that
    /// keeps the values of either apart: they have one value in each row that the JOIN matched.
    pub equal: Vec<(String, String)>,
    /// What its condition says of values that are computed.
    pub computed: ComputedKeys,
    /// The same of each `same_value(...)`, for which two None are equal too.
    pub same: Vec<(String, String)>,
    /// The fields that its condition holds to a constant, and whether that may be None.
    pub fixed: Vec<(String, bool)>,
    /// The fields of the inputs before it that the condition reads; `None` where not known.
    pub reads: Option<Vec<String>>,
    /// Its written condition.
    pub on: Option<Expr>,
    /// Whether it keeps one row at most of its input.
    pub asof: bool,
    /// The place of the input whose list gives its rows, and that list, for an `unnest`.
    pub unnests: Option<(usize, String)>,
}

impl RowJoin {
    /// The pairs of fields of which each says what the other is, as in `a == b` and `a == b - 12`,
    /// and none is None, in each row that the JOIN matched.
    fn required(&self) -> impl Iterator<Item = &(String, String)> {
        self.equal.iter().chain(&self.computed.shifted)
    }

    /// The fields that are None in no row that the JOIN matched.
    fn filled(&self) -> impl Iterator<Item = &String> {
        let fixed = self.fixed.iter().filter(|(_, may_be_none)| !may_be_none);
        (self.required().flat_map(|(left, right)| [left, right]))
            .chain(self.computed.filled.iter().map(|(field, _)| field))
            .chain(fixed.map(|(field, _)| field))
    }

    /// The same, or both are None.
    fn pairs(&self) -> impl Iterator<Item = &(String, String)> {
        self.required().chain(&self.same)
    }

    /// Whether its rows may leave out the input at `place`.
    fn extends(&self, place: usize) -> bool {
        match self.kind {
            AuthoredJoinKind::Left => self.target == place,
            AuthoredJoinKind::Right => place < self.target,
            AuthoredJoinKind::Full => place <= self.target,
            _ => false,
        }
    }

    /// Whether each of the rows that it adds to has the input at `place`, where it is one of `joins`.
    fn always(&self, joins: &[Self], place: usize) -> bool {
        !(joins.iter()).any(|other| other.target < self.target && other.extends(place))
    }
}

/// The equalities entailed by a match. A `same_value` with a non-null side acts as `==`.
/// Where `==` matches a conditional field, its original also has that value.
fn without_none(
    inputs: &[(String, Arc<RowFacts>)],
    joins: &[RowJoin],
    originals: &IndexMap<String, String>,
) -> Vec<RowJoin> {
    let filled = |join: &RowJoin, name: &str| {
        let Some((own, field)) = name.split_once('.') else {
            return false;
        };
        (inputs.iter().enumerate())
            .find(|(_, (binding, _))| binding == own)
            .is_some_and(|(place, (_, rows))| rows.is_present(field) && join.always(joins, place))
    };
    let settled = |join: &RowJoin| {
        let mut join = join.clone();
        let same = std::mem::take(&mut join.same);
        let (equal, same): (Vec<_>, _) = (same.into_iter())
            .partition(|(left, right)| filled(&join, left) || filled(&join, right));
        join.equal.extend(equal);
        join.same = same;
        if !originals.is_empty() {
            let mut implied = Vec::new();
            for (left, right) in &join.equal {
                for (name, other) in [(left, right), (right, left)] {
                    if let Some(field) = originals.get(name) {
                        implied.push((field.clone(), other.clone()));
                    }
                }
            }
            join.equal.extend(implied);
        }
        join
    };
    joins.iter().map(settled).collect()
}

/// The other field of each of `pairs` that has `field`.
fn beside<'a>(pairs: impl Iterator<Item = &'a (String, String)>, field: &str) -> Vec<String> {
    (pairs.flat_map(|(left, right)| [(left, right), (right, left)]))
        .filter(|(this, _)| *this == field)
        .map(|(_, other)| other.clone())
        .collect()
}

/// The JOIN rows before a WHERE of the inputs with these bindings and rows.
#[must_use]
pub fn joined_rows(inputs: &[(String, Arc<RowFacts>)], joins: &[RowJoin]) -> RowFacts {
    use AuthoredJoinKind as Kind;
    let named = |binding: &str, field: &String| format!("{binding}.{field}");
    // Whether a field of the key of `rule` has one value in every row that a JOIN shows of the input
    // at `place`: many rows may have a declared key that is None.
    let fixed = |place: usize, rows: &RowFacts, rule: &RowRule, name: &str, field: &str| {
        let alone = !rule.not_none || rows.is_present(name);
        let matched = joins.iter().filter(|join| match join.kind {
            Kind::Inner => true,
            Kind::Left => join.target == place,
            Kind::Right => place < join.target,
            _ => false,
        });
        (matched.flat_map(|join| &join.fixed))
            .any(|(fixed, may_be_none)| fixed == field && (alone || !may_be_none))
    };
    let mut facts = RowFacts::default();
    let mut optional = OptionalInputs::default();
    // An input that selects rows without giving any is no part of a JOIN row.
    let mut parts = Vec::new();
    for (place, (binding, rows)) in inputs.iter().enumerate() {
        let join = joins.iter().find(|join| join.target == place);
        if join.is_some_and(|join| matches!(join.kind, Kind::Semi | Kind::Anti)) {
            continue;
        }
        let extended = joins.iter().any(|join| join.extends(place));
        optional.add(binding, rows, extended);
        facts.open |= rows.open;
        facts.sqlite |= rows.sqlite;
        facts
            .nulls
            .extend(rows.nulls.iter().map(|name| named(binding, name)));
        if !extended {
            facts
                .present
                .extend(rows.present.iter().map(|name| named(binding, name)));
        }
        facts.if_present.extend(
            rows.if_present
                .iter()
                .map(|(name, field)| (named(binding, name), named(binding, field))),
        );
        for (name, field) in &rows.fields {
            let field = RowFieldFact {
                may_be_none: field.may_be_none || extended,
                ..field.clone()
            };
            facts.fields.insert(named(binding, name), field);
        }
        parts.push((place, binding, &**rows, extended));
    }
    if !optional.fields.is_empty() {
        facts.optional = Some(Arc::new(optional));
    }
    let joins = &without_none(inputs, joins, &facts.if_present);
    let mut nested = Vec::new();
    for (place, binding, rows, extended) in &parts {
        let whole = whole_input(binding, rows);
        let mut lists: HashMap<*const Vec<String>, Arc<Vec<String>>> = HashMap::new();
        // An `inner join` keeps no row where a side of its `==` is None.
        let present = |field: &String| {
            rows.is_present(field) || {
                let name = named(binding, field);
                (joins.iter().filter(|join| join.kind == Kind::Inner)).any(|join| {
                    let mut filled = join.computed.filled.iter();
                    filled.any(|(field, _)| *field == name)
                        || (join.required()).any(|(left, right)| *left == name || *right == name)
                })
            }
        };
        for rule in &rows.rules {
            if *extended && rule.given.is_empty() {
                // The row and its absence agree on no field.
                continue;
            }
            let mut given: Vec<&String> = (rule.given.iter())
                .filter(|name| !fixed(*place, rows, rule, name, &named(binding, name)))
                .collect();
            if *extended && given.is_empty() {
                given = rule.given.iter().collect();
            }
            facts.rules.push(RowRule {
                given: (given.iter())
                    .map(|name| named(binding, name))
                    .chain(rows.outer.iter().cloned())
                    .collect(),
                agreed: if rule.is_key() {
                    Arc::clone(&whole)
                } else {
                    let list = lists.entry(Arc::as_ptr(&rule.agreed)).or_insert_with(|| {
                        let names = rule.agreed.iter().map(|name| named(binding, name));
                        Arc::new(names.collect())
                    });
                    Arc::clone(list)
                },
                not_none: if rule.not_none {
                    !given.into_iter().all(present)
                } else {
                    *extended && !given.into_iter().any(present)
                },
                relied: rule.relied.clone(),
            });
        }
        // Keep the identities of a joined table's inputs separate on every
        // read. Only the rule requiring them all identifies this binding.
        if rows.outer.is_empty()
            && let Some(keys) = &rows.input_keys
        {
            for rule in keys.iter() {
                if nested.len() > KEY_NAMES {
                    break;
                }
                if *extended && rule.given.is_empty() {
                    continue;
                }
                let Some(row) = rule.agreed.last() else {
                    continue;
                };
                let row = if row == ROW {
                    row_of(binding)
                } else {
                    named(binding, row)
                };
                // If the enclosing input may be absent, require present values
                // before using an inner key. Links name only rows.
                let fields = rule.given.iter().any(|name| !name.ends_with('.'));
                nested.push(RowRule {
                    given: rule.given.iter().map(|name| named(binding, name)).collect(),
                    agreed: Arc::new(vec![row]),
                    not_none: rule.not_none || *extended && fields,
                    relied: rule.relied.clone(),
                });
            }
        }
    }
    if !nested.is_empty() && nested.len() <= KEY_NAMES {
        facts.input_keys = Some(Arc::new(nested));
    }
    for join in joins {
        let Some((own, _)) = inputs.get(join.target) else {
            continue;
        };
        // An element stands in the list of one row.
        let outer = join.unnests.as_ref();
        if let Some((outer, rows)) = outer.and_then(|(place, _)| inputs.get(*place)) {
            facts.rules.push(RowRule {
                given: vec![row_of(own)],
                agreed: whole_input(outer, rows),
                not_none: !matches!(join.kind, Kind::Inner | Kind::Cross),
                relied: Vec::new(),
            });
        }
        let sided = |name: &str| name.starts_with(&row_of(own));
        for (left, right) in join.pairs() {
            for (from, to) in [(left, right), (right, left)] {
                let not_none = match join.kind {
                    Kind::Inner => false,
                    // Only a row with a match has a value of the input that may be missing.
                    Kind::Left if sided(from) => true,
                    Kind::Right if !sided(from) => true,
                    _ => continue,
                };
                facts.rules.push(RowRule {
                    given: vec![from.clone()],
                    agreed: Arc::new(vec![to.clone()]),
                    not_none,
                    relied: Vec::new(),
                });
            }
        }
        for (field, reads) in &join.computed.filled {
            if join.kind == Kind::Inner {
                facts.rules.push(RowRule {
                    given: reads.clone(),
                    agreed: Arc::new(vec![field.clone()]),
                    not_none: false,
                    relied: Vec::new(),
                });
            }
        }
        // The input that a JOIN leaves out where nothing matches: whether a row has a match depends
        // on each field that the condition reads.
        let Some(reads) = &join.reads else { continue };
        for (place, binding, rows, _) in &parts {
            let targeted = *place == join.target;
            let mut base: Vec<String> = match join.kind {
                Kind::Left if targeted => reads.clone(),
                Kind::Inner if targeted && join.asof => reads.clone(),
                Kind::Right | Kind::Full if *place < join.target => vec![row_of(own)],
                Kind::Full if targeted => (parts.iter())
                    .filter(|(earlier, ..)| *earlier < join.target)
                    .map(|(_, earlier, ..)| row_of(earlier))
                    .collect(),
                _ => continue,
            };
            base.extend(rows.outer.iter().cloned());
            let whole = whole_input(binding, rows);
            if join.asof {
                facts.rules.push(RowRule {
                    given: base,
                    agreed: whole,
                    not_none: false,
                    relied: Vec::new(),
                });
                continue;
            }
            // The key of an input of one row, or one that constants hold, says nothing of the rows
            // that another JOIN gives without it, unless the condition compares one of its fields:
            // those match nothing. `told` says which rows these are: a later JOIN leaves out each
            // input before it, also one that every row had until this JOIN.
            let full = join.kind == Kind::Full;
            let of_input = |name: &String| name.starts_with(&row_of(binding));
            // A field of the input that the rows on the other side of the JOIN fill with a value,
            // which they know: `base` holds what they are.
            let filled = |field: &String| {
                (join.computed.filled.iter()).any(|(name, reads)| {
                    let own = |read: &String| read.starts_with(&row_of(own));
                    name == field && reads.iter().all(|read| own(read) != targeted)
                })
            };
            let compared = (join.required()).any(|(left, right)| of_input(left) != of_input(right))
                || (join.computed.filled.iter()).any(|(name, _)| of_input(name) && filled(name));
            let only =
                !(joins.iter()).any(|other| other.target != join.target && other.extends(*place));
            let told = if only || !full && (compared || !targeted && join.always(joins, *place)) {
                Some(Vec::new())
            } else {
                (parts.iter())
                    .take_while(|(earlier, ..)| join.kind == Kind::Left && *earlier < *place)
                    .find(|(earlier, ..)| join.always(joins, *earlier))
                    .map(|(_, earlier, ..)| vec![row_of(earlier)])
            };
            for rule in rows.rules.iter().filter(|rule| rule.is_key()) {
                if full && !rule.given.is_empty() {
                    // Many rows without a match have none of the fields that name one. But a row of
                    // the other side matches one at most, where it is there.
                    let other = |name| {
                        let others = beside(join.required(), &named(binding, name));
                        (others.iter()).any(|other| other.starts_with(&row_of(own)) != targeted)
                    };
                    if rule.given.iter().all(other) {
                        facts.rules.push(RowRule {
                            given: base.clone(),
                            agreed: Arc::clone(&whole),
                            not_none: true,
                            relied: rule.relied.clone(),
                        });
                    }
                    continue;
                }
                // Whether a row without a value of any field of the key may match one of the input,
                // as `same_value` has it: so may a row without the input that another JOIN gives.
                let mut empty = true;
                let matched: Option<Vec<String>> = (rule.given.iter())
                    .map(|name| (name, named(binding, name)))
                    .filter(|(name, field)| !fixed(*place, rows, rule, name, field))
                    .filter(|(_, field)| {
                        let filled = filled(field);
                        empty &= !filled;
                        !filled
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|(name, field)| {
                        let filled = rows.is_present(name);
                        let equal = beside(join.required(), &field);
                        empty &= equal.is_empty() && !filled;
                        // Many rows may have a declared key that is None.
                        let same = if filled || !rule.not_none {
                            beside(join.same.iter(), &field)
                        } else {
                            Vec::new()
                        };
                        let other = (equal.iter().chain(&same)).find(|other| !of_input(other));
                        // A field that no row of the input has None says itself whether there is a
                        // match, and so does `base` of a key by which one row at most has a None.
                        (other.or_else(|| equal.first()).cloned())
                            .or_else(|| (filled || !rule.not_none).then_some(field))
                    })
                    .collect();
                let told = if empty {
                    told.clone()
                } else {
                    Some(Vec::new())
                };
                let given = (matched.zip(told)).map(|(matched, told)| [matched, told].concat());
                if let Some(given) = given {
                    facts.rules.push(RowRule {
                        given: given.into_iter().chain(base.iter().cloned()).collect(),
                        agreed: Arc::clone(&whole),
                        not_none: false,
                        relied: rule.relied.clone(),
                    });
                }
            }
        }
    }
    facts.rules.push(RowRule::key(
        (parts.iter())
            .map(|(_, binding, ..)| row_of(binding))
            .collect(),
        false,
        Vec::new(),
    ));
    let (merged, rules) = computed::merged_keys(inputs, joins);
    facts.merged = merged;
    facts.rules.extend(rules);
    facts
}

/// The JOINs of a relation of a single file.
fn file_joins(
    ast: &Ast,
    info: &RelationJoinsInfo,
    inputs: &[(String, Arc<RowFacts>)],
) -> Vec<RowJoin> {
    // As the condition's own scope reads a name: one that a later input has too is no other field.
    let read = |expression: Expr| {
        let read = info.field_reads.get(&expression)?;
        let place = (info.inputs.iter()).position(|input| input.ordinal == read.input)?;
        let (binding, rows) = inputs.get(place)?;
        let field = rows.fields.get(&read.field);
        let kind = field.and_then(|field| field.type_name.as_deref());
        Some((place, format!("{binding}.{}", read.field), kind))
    };
    (info.joins.iter())
        .map(|join| {
            let on = (ast.get(join.clause).on_clause).map(|on| ast.get(on).expression);
            let target = (info.inputs.iter())
                .position(|input| input.ordinal == join.target_input)
                .unwrap_or(usize::MAX);
            let typed = |field| read(field).map(|(_, name, kind)| (name, kind.map(str::to_owned)));
            let equal = (on.into_iter())
                .flat_map(|on| _and_tree(ast, on))
                .filter_map(|test| {
                    let (left, right) = equality(ast, test)?;
                    let ((_, left, kind), (_, right, other)) = (read(left)?, read(right)?);
                    keeps_key_distinctions(kind, other).then_some((left, right))
                })
                .collect();
            let own = inputs.get(target).map_or("", |(binding, _)| binding);
            let earlier = |field| {
                let (place, name, _) = read(field)?;
                Some((place != target).then_some(name))
            };
            RowJoin {
                kind: join.kind,
                target,
                equal,
                computed: computed::computed_keys(ast, on, own, &typed),
                same: same_values(ast, on, &typed),
                fixed: held_by(ast, on, &typed),
                reads: on.map_or(Some(Vec::new()), |on| plain_reads(ast, on, &earlier)),
                on,
                asof: join.latest.is_some(),
                unnests: None,
            }
        })
        .collect()
}

/// The two fields of each top-level `and` test `same_value(a, b)` of a JOIN's condition that keeps
/// the values of either apart, where `field` gives the name and the type of one that an expression
/// reads.
#[must_use]
pub fn same_values(
    ast: &Ast,
    on: Option<Expr>,
    field: &dyn Fn(Expr) -> Option<(String, Option<String>)>,
) -> Vec<(String, String)> {
    (on.into_iter())
        .flat_map(|on| _and_tree(ast, on))
        .filter_map(|test| {
            let (left, right) = same_value(ast, test)?;
            let ((left, kind), (right, other)) = (field(left)?, field(right)?);
            keeps_key_distinctions(kind.as_deref(), other.as_deref()).then_some((left, right))
        })
        .collect()
}

/// The fields that a top-level `and` test of a JOIN's condition compares with a constant by `==` or
/// `same_value(...)`, and whether they may be None then, where `field` gives the name and the type
/// of one that an expression reads.
#[must_use]
pub fn held_by(
    ast: &Ast,
    on: Option<Expr>,
    field: &dyn Fn(Expr) -> Option<(String, Option<String>)>,
) -> Vec<(String, bool)> {
    (on.into_iter())
        .flat_map(|on| _and_tree(ast, on))
        .filter_map(|test| Some((alike(ast, test)?, same_value(ast, test).is_some())))
        .flat_map(|((left, right), same)| [(left, right, same), (right, left, same)])
        .filter_map(|(side, other, same)| {
            let (name, kind) = field(side)?;
            let constant = constant(
                ast,
                other,
                kind.as_deref(),
                &|name| name,
                &HashMap::new(),
                &mut HashMap::new(),
            )?;
            fixes(kind.as_deref(), constant.type_name.as_deref())
                .then_some((name, same && constant.may_be_none))
        })
        .collect()
}

/// Whether a field of type `kind` that equals a constant of type `constant` has one value.
fn fixes(kind: Option<&str>, constant: Option<&str>) -> bool {
    // A number equals one Float at most, but may equal several values as one.
    keeps_key_distinctions(kind, constant)
        || kind == Some("Float") && matches!(constant, Some("Int" | "Decimal"))
}

/// A value that every row has alike, with the names in it as `resolve` reads them. `seen` keeps
/// what each sum, difference and product is: the values of `let`s that read one twice double.
fn constant(
    ast: &Ast,
    expression: Expr,
    beside: Option<&str>,
    resolve: &dyn Fn(Expr) -> Expr,
    captured: &HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
    seen: &mut HashMap<Id<BinaryExpr>, Option<RowFieldFact>>,
) -> Option<RowFieldFact> {
    let typed = |name: &str, may_be_none| RowFieldFact {
        may_be_none,
        type_name: Some(name.to_owned()),
        digits: Digits::default(),
    };
    match resolve(expression) {
        Expr::LiteralExpr(id) => match ast.get(id).value {
            LiteralValue::None => None,
            LiteralValue::Bool(_) => Some("Bool"),
            LiteralValue::Int(_) => Some("Int"),
            LiteralValue::Float(_) => Some("Float"),
            LiteralValue::Decimal(_) => Some("Decimal"),
            // It also writes a Date, a Timestamp and a member of an enum.
            LiteralValue::Str(_) => beside.or(Some("Text")),
            LiteralValue::Date(_) => Some("Date"),
            LiteralValue::DateTime(_) => Some("Timestamp"),
        }
        .map(|name| typed(name, false)),
        Expr::ParameterRefExpr(id) => {
            let read = ast.get(id);
            Some(typed(
                &read.type_name,
                read.nullability != Nullability::NotNull,
            ))
        }
        Expr::CapturedFieldExpr(id) => captured.get(&id).cloned(),
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => {
            constant(ast, ast.get(id).operand, beside, resolve, captured, seen)
        }
        Expr::BinaryExpr(id) if ["+", "-", "*"].contains(&ast.get(id).operator.as_str()) => {
            if let Some(known) = seen.get(&id) {
                return known.clone();
            }
            let node = ast.get(id);
            let mut side = |side| constant(ast, side, None, resolve, captured, seen);
            let sides = side(node.left).zip(side(node.right));
            let value = sides.and_then(|(left, right)| {
                let kind = match (left.type_name.as_deref()?, right.type_name.as_deref()?) {
                    ("Int", "Int") => "Int",
                    ("Int" | "Decimal", "Int" | "Decimal") => "Decimal",
                    _ => return None,
                };
                Some(typed(kind, left.may_be_none || right.may_be_none))
            });
            seen.insert(id, value.clone());
            value
        }
        Expr::CastExpr(id) => {
            let value = constant(ast, ast.get(id).value, None, resolve, captured, seen)?;
            Some(typed(&ast.get(ast.get(id).target).name, value.may_be_none))
        }
        _ => None,
    }
}

/// The `binding.field` of a captured field in the relation that JOINs the `let`.
fn captured_name(ast: &Ast, read: Id<CapturedFieldExpr>) -> String {
    let read = ast.get(read);
    format!("{}.{}", read.capture, read.field)
}

/// The `binding.field` that `expression` reads.
fn joined_name(ast: &Ast, expression: Expr) -> Option<String> {
    match expression {
        Expr::DottedNameExpr(id) if ast.get(id).parts.len() == 2 => {
            Some(ast.get(id).parts.join("."))
        }
        _ => None,
    }
}

/// The earlier fields that a condition reads, if `field` knows each name in it.
fn plain_reads(
    ast: &Ast,
    expression: Expr,
    field: &dyn Fn(Expr) -> Option<Option<String>>,
) -> Option<Vec<String>> {
    let mut read = BTreeSet::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expr::NameExpr(_) | Expr::DottedNameExpr(_) => read.extend(field(node)?),
            Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) => {}
            _ if is_opaque(node) => return None,
            _ => pending.extend(child_expressions(ast, node)),
        }
    }
    Some(read.into_iter().collect())
}

/// Whether what `expression` reads is not among its own children.
fn is_opaque(expression: Expr) -> bool {
    matches!(
        expression,
        Expr::NameExpr(_)
            | Expr::DottedNameExpr(_)
            | Expr::WindowExpr(_)
            | Expr::GeneratorExpr(_)
            | Expr::AnyExpr(_)
            | Expr::RelationExistsExpr(_)
            | Expr::RelationMembershipExpr(_)
            | Expr::RelationScalarExpr(_)
            | Expr::CollectRelationExpr(_)
    )
}

/// The two sides of a top-level `==`.
pub(crate) fn equality(ast: &Ast, expression: Expr) -> Option<(Expr, Expr)> {
    match expression {
        Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
            Some((ast.get(id).left, ast.get(id).right))
        }
        _ => None,
    }
}

/// The two sides of a top-level `==` or `same_value(...)`.
fn alike(ast: &Ast, expression: Expr) -> Option<(Expr, Expr)> {
    equality(ast, expression).or_else(|| same_value(ast, expression))
}

/// The two operands of `same_value(...)`.
fn same_value(ast: &Ast, expression: Expr) -> Option<(Expr, Expr)> {
    match expression {
        Expr::CallExpr(call) if _callee_name(ast, call) == "same_value" => {
            let [left, right] = ast.get(call).arguments[..] else {
                return None;
            };
            Some((left, right))
        }
        _ => None,
    }
}

/// A place whose result depends on the order of rows that tie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderSite {
    Limit(Id<LimitClause>),
    Window(Id<WindowExpr>),
    Aggregate(Id<CallExpr>),
}

/// The proof of one site: the declared keys it rests on, or why ties may change the result.
pub struct OrderProof {
    pub site: OrderSite,
    pub keys: Result<Vec<SourceKey>, Arc<Diagnostic>>,
    /// Whether rows tie in the order of a window and agree on every value that the result reads.
    /// Two such windows are right where the database takes these rows in one order for both.
    pub tied: bool,
}

/// The one value of a column in all the rows that a reader takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OneValue {
    None,
    Bool(bool),
    Level(u64),
}

/// The literal sites that a statement binds independently, and the SELECT items
/// its ORDER BY keys read (also where a key repeats the selected expression).
pub struct OrderBindings {
    pub slots: HashSet<Expr>,
    pub selected: HashMap<Id<OrderItem>, usize>,
}

/// One table or query over rows whose facts are known.
pub struct OrderedRelation<'a> {
    ast: &'a Ast,
    definition: TableDefOrQueryDef,
    input: &'a RowFacts,
    /// All of its rows, where `input` has those alone that have each input of a JOIN.
    all: &'a RowFacts,
    bindings: Option<&'a OrderBindings>,
    /// Each captured field that it reads.
    captured: &'a HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
    /// The fields of its own row on which each value that it reads from a relation depends, as
    /// `(input, field)`.
    reads: &'a HashMap<Expr, Vec<(String, String)>>,
    /// What each call of a relationship in it stands for.
    calls: &'a HashMap<Expr, Expr>,
    joined: bool,
    /// As [`Self::bare`].
    bare: OnceCell<HashMap<&'a str, Option<&'a str>>>,
    qualifier: String,
    /// As in [`Named`].
    lets: Arc<IndexMap<String, Expr>>,
    windows: IndexMap<String, Id<NamedWindowDeclaration>>,
    outputs: Arc<IndexMap<String, Expr>>,
    used: Arc<OnceLock<Vec<Id<WindowExpr>>>>,
    r#where: Option<Expr>,
    group: Option<Vec<Expr>>,
    qualify: Option<Expr>,
    order: Option<Id<OrderByClause>>,
    limit: Option<Id<LimitClause>>,
    distinct: bool,
    /// The rules of the rows that WHERE keeps.
    rules: Vec<RowRule>,
    /// For `x if test else None`, the result is present only where `x` is.
    conditionals: HashMap<String, String>,
    /// The grouping sets of a GROUP BY that has several, as places among the keys.
    sets: Vec<Vec<usize>>,
    /// Only the detail rows of the GROUP BY that this relation reads.
    details: Option<&'a GroupDetails>,
    /// GROUP BY makes one row for each value of its keys, None included, and for each of its sets.
    grouped: Vec<RowRule>,
    /// See [`Self::flags_of`].
    flags: Vec<(Expr, String)>,
    /// The fields that are never None in those rows.
    present: HashSet<String>,
    /// The fields and values that have one value in all of them.
    fixed: IndexSet<String>,
    /// Those of them that are None.
    nulls: BTreeSet<String>,
    /// The Bool or the number that WHERE keeps a field at in all of them.
    truth: BTreeMap<String, OneValue>,
    /// The fields that WHERE keeps equal to a captured one, with its name as in `RowFacts::outer`.
    equal_outer: Vec<(String, String)>,
    /// The name of each computed value read so far.
    values: RefCell<HashMap<Expr, String>>,
    /// The name of the first value of each computation.
    computed: RefCell<HashMap<String, String>>,
    /// The first SELECT item, and the first `let`, that shows each value.
    names: OnceCell<[HashMap<String, String>; 2]>,
}

/// Whether `definition` has a LIMIT, a window or an ordered aggregate.
#[must_use]
pub fn has_order_site(ast: &Ast, definition: TableDefOrQueryDef) -> bool {
    of_definition!(ast, definition, |node| node.limit_clause.is_some())
        || any_value(ast, definition, &|node| match node {
            Expr::WindowExpr(_) => true,
            Expr::CallExpr(call) => !ast.get(call).aggregate_order_by.is_empty(),
            _ => false,
        })
}

/// Whether `test` holds for a value that `definition` selects, names or keeps rows by after its
/// windows, or for a part of it.
fn any_value(ast: &Ast, definition: TableDefOrQueryDef, test: &dyn Fn(Expr) -> bool) -> bool {
    let values = of_definition!(ast, definition, |node| {
        let selected = node
            .select_items
            .iter()
            .map(|item| ast.get(*item).expression);
        let lets = (node
            .naming_declarations
            .iter()
            .map(|item| ast.get(*item).expression))
        .chain(
            (node.let_clause.iter())
                .flat_map(|clause| &ast.get(*clause).bindings)
                .map(|item| ast.get(*item).expression),
        );
        let qualify = node.qualify_clause.map(|clause| ast.get(clause).expression);
        selected.chain(lets).chain(qualify).collect::<Vec<Expr>>()
    });
    any_expression(ast, values, test)
}

/// Whether `test` is true of the value of one of `outputs` of `definition`.
fn any_output(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    outputs: &BTreeSet<String>,
    test: &dyn Fn(Expr) -> bool,
) -> bool {
    of_definition!(ast, definition, |node| {
        (node.select_items.iter()).any(|item| {
            test(ast.get(*item).expression)
                && _output_name(ast, *item).is_some_and(|name| outputs.contains(name))
        })
    })
}

/// The fields of its one input that `definition` shows as `outputs`, where it only names them.
fn renamed(
    ast: &Ast,
    definition: TableDefOrQueryDef,
    outputs: &BTreeSet<String>,
    is_field: &mut dyn FnMut(&str) -> bool,
) -> Option<BTreeSet<String>> {
    of_definition!(ast, definition, |node| {
        if !node.join_clauses.is_empty()
            || !node.naming_declarations.is_empty()
            || node.let_clause.is_some()
            || node.group_by_clause.is_some()
            || node.distinct_clause.is_some()
        {
            return None;
        }
        let fields: Option<Vec<String>> = (node.select_items.iter())
            .filter(|item| _output_name(ast, **item).is_some_and(|name| outputs.contains(name)))
            .map(|item| match ast.get(*item).expression {
                Expr::NameExpr(id) => Some(ast.get(id).name.clone()).filter(|name| is_field(name)),
                _ => None,
            })
            .collect();
        (fields.filter(|fields| fields.len() == outputs.len()))
            .map(|fields| fields.into_iter().collect())
    })
}

fn any_expression(ast: &Ast, mut pending: Vec<Expr>, test: &dyn Fn(Expr) -> bool) -> bool {
    while let Some(node) = pending.pop() {
        if test(node) {
            return true;
        }
        pending.extend(child_expressions(ast, node));
    }
    false
}

/// The values of `lets` by their names, without one that reads itself or a later one, and what reads
/// such a one: another error says so, and a walk that follows the names of the others ends.
fn read_in_order(ast: &Ast, lets: &[(String, Expr)]) -> IndexMap<String, Expr> {
    let names: HashSet<&String> = lets.iter().map(|(name, _)| name).collect();
    let mut values = IndexMap::new();
    for (name, value) in lets {
        let ahead = any_expression(ast, vec![*value], &|node| {
            matches!(node, Expr::NameExpr(id) if names.contains(&ast.get(id).name)
                && !values.contains_key(&ast.get(id).name))
        });
        if !ahead {
            values.entry(name.clone()).or_insert(*value);
        }
    }
    values
}

/// What a table or query names, read once for all that is asked of its rows.
#[derive(Clone, Debug)]
pub struct Named {
    lets: Arc<IndexMap<String, Expr>>,
    /// The SELECT items by their output names.
    outputs: Arc<IndexMap<String, Expr>>,
    /// As [`OrderedRelation::used_windows`].
    used: Arc<OnceLock<Vec<Id<WindowExpr>>>>,
}

impl Named {
    #[must_use]
    pub fn new(ast: &Ast, definition: TableDefOrQueryDef) -> Self {
        #[cfg(feature = "forge-counters")]
        crate::forge_counters::hit("semantic.total_order.Named");
        of_definition!(ast, definition, |node| {
            let lets = (node.naming_declarations.iter())
                .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression))
                .chain(
                    (node.let_clause.iter())
                        .flat_map(|clause| &ast.get(*clause).bindings)
                        .map(|item| (ast.get(*item).name.clone(), ast.get(*item).expression)),
                );
            let outputs = (node.select_items.iter()).filter_map(|item| {
                let name = _output_name(ast, *item)?.to_owned();
                Some((name, ast.get(*item).expression))
            });
            Self {
                lets: Arc::new(read_in_order(ast, &lets.collect::<Vec<_>>())),
                outputs: Arc::new(outputs.collect()),
                used: Arc::default(),
            }
        })
    }
}

/// What a set of fields leads to.
struct Closure<'a> {
    known: HashSet<Cow<'a, str>>,
    steps: Vec<(&'a RowRule, Vec<&'a str>)>,
}

impl Closure<'_> {
    fn knows(&self, name: &str) -> bool {
        self.known.contains(name)
    }

    fn names(&self) -> impl Iterator<Item = String> {
        self.known.iter().map(ToString::to_string)
    }

    /// The declared keys of the steps that lead to `needed`.
    fn relied(&self, needed: Vec<String>) -> Vec<SourceKey> {
        self.trace(needed).0
    }

    /// The same, and every name that those steps need.
    fn trace(&self, needed: Vec<String>) -> (Vec<SourceKey>, HashSet<String>) {
        let mut needed: HashSet<String> = needed.into_iter().collect();
        let mut keys: Vec<SourceKey> = Vec::new();
        for (rule, added) in self.steps.iter().rev() {
            if added.iter().any(|name| needed.contains(*name)) {
                needed.extend(rule.given.iter().cloned());
                keys.extend(rule.relied.iter().rev());
            }
        }
        keys.reverse();
        let mut seen = HashSet::new();
        keys.retain(|key| seen.insert(*key));
        (keys, needed)
    }
}

fn close<'a>(
    rules: impl Iterator<Item = &'a RowRule> + Clone,
    present: impl Fn(&str) -> bool,
    given: impl IntoIterator<Item = String>,
) -> Closure<'a> {
    let closure = Closure {
        known: given.into_iter().map(Cow::Owned).collect(),
        steps: Vec::new(),
    };
    extend_closure(closure, rules, present)
}

fn extend_closure<'a>(
    mut closure: Closure<'a>,
    rules: impl Iterator<Item = &'a RowRule> + Clone,
    present: impl Fn(&str) -> bool,
) -> Closure<'a> {
    // The row of an input is there where a field of it is not None.
    let filled = |closure: &Closure<'_>, given: &[String]| {
        let (rows, fields): (Vec<_>, Vec<_>) = given.iter().partition(|name| name.ends_with('.'));
        let is_there = |row: &String| {
            let mut known = closure.known.iter();
            known.any(|name| name.len() > row.len() && name.starts_with(row) && present(name))
        };
        fields.iter().all(|name| present(name))
            && (rows.is_empty() || rows.iter().any(|row| is_there(row)))
    };
    let mut reached: HashSet<*const Vec<String>> = HashSet::new();
    loop {
        let before = closure.steps.len();
        for rule in rules.clone() {
            let list = Arc::as_ptr(&rule.agreed);
            if reached.contains(&list)
                || !rule.given.iter().all(|name| closure.knows(name))
                || (rule.not_none && !filled(&closure, &rule.given))
            {
                continue;
            }
            reached.insert(list);
            let added: Vec<&str> = (rule.agreed.iter().map(String::as_str))
                .filter(|name| closure.known.insert(Cow::Borrowed(name)))
                .collect();
            if !added.is_empty() {
                closure.steps.push((rule, added));
            }
        }
        if closure.steps.len() == before {
            return closure;
        }
    }
}

impl<'a> OrderedRelation<'a> {
    /// `input` holds the rows of the relation's FROM, or of all its inputs where it has a JOIN.
    #[must_use]
    pub fn new(
        ast: &'a Ast,
        definition: TableDefOrQueryDef,
        input: &'a RowFacts,
        captured: &'a HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
        reads: &'a HashMap<Expr, Vec<(String, String)>>,
        calls: &'a HashMap<Expr, Expr>,
    ) -> Self {
        let named = Named::new(ast, definition);
        Self::of(ast, definition, named, input, captured, reads, calls).analyzed(None)
    }

    /// Use the statement's bindings from the first computation of row facts.
    #[must_use]
    pub fn from_select<R>(
        ast: &'a Ast,
        select: &'a once::Select<R>,
        input: &'a RowFacts,
        bindings: Option<&'a OrderBindings>,
    ) -> Self {
        Self::of(
            ast,
            select.definition,
            select.named.clone(),
            input,
            &select.captured,
            &select.reads,
            &select.calls,
        )
        .analyzed(bindings)
    }

    fn of(
        ast: &'a Ast,
        definition: TableDefOrQueryDef,
        named: Named,
        input: &'a RowFacts,
        captured: &'a HashMap<Id<CapturedFieldExpr>, RowFieldFact>,
        reads: &'a HashMap<Expr, Vec<(String, String)>>,
        calls: &'a HashMap<Expr, Expr>,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        crate::forge_counters::hit("semantic.total_order.OrderedRelation");
        of_definition!(ast, definition, |node| {
            let from = ast.get(node.from_clause);
            Self {
                ast,
                definition,
                input,
                all: input,
                bindings: None,
                captured,
                reads,
                calls,
                joined: !node.join_clauses.is_empty(),
                bare: OnceCell::new(),
                qualifier: (from.binding_name.clone()).unwrap_or_else(|| from.source_name.clone()),
                lets: named.lets,
                windows: (node.named_windows.iter())
                    .map(|item| (ast.get(*item).name.clone(), *item))
                    .collect(),
                outputs: named.outputs,
                used: named.used,
                r#where: node.where_clause.map(|clause| ast.get(clause).expression),
                group: node.group_by_clause.map(|clause| {
                    (ast.get(clause).items.iter())
                        .map(|item| name_expression(ast.get(*item).key))
                        .collect()
                }),
                qualify: node.qualify_clause.map(|clause| ast.get(clause).expression),
                order: node.order_by_clause,
                limit: node.limit_clause,
                distinct: node.distinct_clause.is_some(),
                rules: input.rules.clone(),
                conditionals: HashMap::new(),
                sets: sets_of(ast, node.group_by_clause),
                details: None,
                grouped: Vec::new(),
                flags: Vec::new(),
                present: input.present.clone(),
                fixed: IndexSet::new(),
                nulls: input.nulls.clone(),
                truth: BTreeMap::new(),
                equal_outer: Vec::new(),
                values: RefCell::default(),
                computed: RefCell::default(),
                names: OnceCell::new(),
            }
        })
    }

    fn analyzed(mut self, bindings: Option<&'a OrderBindings>) -> Self {
        self.bindings = bindings;
        if let Some(test) = self.r#where {
            self.keep(test);
        }
        if let Some(inputs) = &self.input.optional {
            inputs.restore(&mut self.present);
        }
        if self.sets.is_empty() && !self.joined {
            self.details = self
                .input
                .details
                .as_deref()
                .filter(|detail| detail.remaining(&self).next().is_none());
        }
        // A non-null test on a conditional output also establishes its original value.
        for (name, field) in &self.input.if_present {
            if self.is_present(name) {
                self.present.insert(field.clone());
                self.rules
                    .push(RowRule::conditional(name.clone(), field.clone()));
            }
        }
        if let Some(details) = &self.input.details
            && !details.masks.is_empty()
        {
            let present: HashSet<_> = self
                .present
                .iter()
                .filter_map(|name| details.masks.get(name))
                .collect();
            for (name, slot) in &details.masks {
                if present.contains(slot) {
                    self.present.insert(name.clone());
                }
            }
        }
        self.read_conditionals();
        self.read_computed();
        if let Some(keys) = &self.group {
            let keys: Vec<String> = (keys.iter().map(|key| self.atom(*key, false))).collect();
            let sets = &self.sets;
            let totalled = (keys.iter().enumerate())
                .filter(|(place, _)| sets.iter().any(|set| !set.contains(place)))
                .map(|(_, key)| key.clone())
                .collect();
            self.flags = self.flags_of(&totalled);
            self.grouped = self.group_rules(keys, &totalled);
        }
        self
    }

    /// The rules of the rows of a GROUP BY over `keys`. Over several sets a key that some set lacks
    /// needs its flag beside it: a None there may be a total or a group. A key that is never None
    /// in the input shows its flag, and `grouping_id` the flags of all its keys: it stands for each
    /// flag that the query does not select.
    fn group_rules(&self, keys: Vec<String>, totalled: &HashSet<String>) -> Vec<RowRule> {
        let rule = |given, agreed| RowRule {
            given,
            agreed: Arc::new(agreed),
            not_none: false,
            relied: Vec::new(),
        };
        let flag = |key: &String| flag_atom(std::slice::from_ref(key));
        let totalled: Vec<&String> = keys.iter().filter(|key| totalled.contains(*key)).collect();
        let shown = totalled.iter().filter(|key| self.is_present(key));
        let mut rules: Vec<RowRule> =
            (shown.map(|key| rule(vec![(*key).clone()], vec![flag(key)]))).collect();
        for value in self
            .outputs
            .values()
            .filter(|value| is_flag(self.ast, **value))
        {
            let of: Vec<String> = (child_expressions(self.ast, *value).into_iter())
                .map(|key| self.atom(key, false))
                .collect();
            let (whole, flags) = (flag_atom(&of), of.iter().map(flag));
            let flags: Vec<String> = flags.collect();
            rules.push(rule(vec![whole.clone()], flags.clone()));
            rules.push(rule(flags, vec![whole]));
        }
        let flags = self.flags.iter().map(|(_, flag)| flag.clone());
        let given: IndexSet<String> = keys.into_iter().chain(flags).collect();
        rules.push(RowRule::key(given.into_iter().collect(), false, Vec::new()));
        rules
    }

    /// The flag that each key of `totalled` needs beside it in a key of the groups, with the key as
    /// the GROUP BY writes it: its own, or the first selected `grouping_id` of it where the query
    /// selects that alone.
    fn flags_of(&self, totalled: &HashSet<String>) -> Vec<(Expr, String)> {
        let atom = |key: Expr| self.atom(key, false);
        let selected = self
            .outputs
            .values()
            .filter(|value| is_flag(self.ast, **value));
        let selected: Vec<Vec<String>> = selected
            .map(|value| (child_expressions(self.ast, *value).into_iter().map(atom)).collect())
            .collect();
        (self.group.iter().flatten())
            .map(|key| (*key, atom(*key)))
            .filter(|(_, name)| totalled.contains(name) && !self.is_present(name))
            .map(|(key, name)| {
                let own = std::slice::from_ref(&name);
                let mut others = selected
                    .iter()
                    .filter(|_| !selected.iter().any(|of| of == own));
                let shown = others.find(|of| of.contains(&name));
                (key, flag_atom(shown.map_or(own, Vec::as_slice)))
            })
            .collect()
    }

    /// The one field of a JOIN's inputs with each bare name.
    fn bare(&self) -> &HashMap<&'a str, Option<&'a str>> {
        self.bare.get_or_init(|| {
            let mut fields = HashMap::new();
            for name in self.input.fields.keys().filter(|_| self.joined) {
                let bare = name.split_once('.').map_or(name.as_str(), |(_, bare)| bare);
                (fields.entry(bare))
                    .and_modify(|field| *field = None)
                    .or_insert(Some(name.as_str()));
            }
            fields
        })
    }

    /// The facts of the rows for which `test` is true.
    fn keep(&mut self, test: Expr) {
        let mut same = Vec::new();
        for test in self.tests(test) {
            let (value, truth) = self.tested(test);
            if let Some((name, value)) = (self.field(value))
                .map(|name| (name, OneValue::Bool(truth)))
                .or_else(|| self.numbered_value(test))
            {
                self.truth.insert(name, value);
            }
            if let Expr::IsNullExpr(id) = test {
                let test = self.ast.get(id);
                if test.negated {
                    self.fill(test.value);
                } else {
                    let name = self.atom(test.value, false);
                    self.fixed.insert(name.clone());
                    self.nulls.insert(name);
                }
                continue;
            }
            if let Expr::ComparisonExpr(id) = test {
                let test = self.ast.get(id);
                if ["==", "<", "<=", ">", ">="].contains(&test.operator.as_str()) {
                    self.fill(test.left);
                    self.fill(test.right);
                }
            }
            // Two None are one value too.
            let Some((mut left, mut right)) = alike(self.ast, test) else {
                continue;
            };
            if equality(self.ast, test).is_some() {
                let typed = |node| {
                    let name = self.direct_field(node)?;
                    let kind = self.input.fields.get(&name)?.type_name.clone();
                    Some((name, kind))
                };
                // The `Int` that `month - 12` is one value of.
                let plain = |side| {
                    let side = self.resolve(side, false);
                    let own = computed::unshifted(self.ast, side);
                    let is_int = typed(own).is_some_and(|(_, kind)| kind.as_deref() == Some("Int"));
                    if is_int { own } else { side }
                };
                (left, right) = (plain(left), plain(right));
                let filled = [(left, right), (right, left)]
                    .map(|(side, other)| computed::filled_by(self.ast, side, other, &typed));
                let filled = filled.into_iter().flatten().map(|(name, given)| RowRule {
                    given,
                    agreed: Arc::new(vec![name]),
                    not_none: false,
                    relied: Vec::new(),
                });
                self.rules.extend(filled.collect::<Vec<_>>());
            }
            for (side, other) in [(left, right), (right, left)] {
                let Some(name) = self.field(side) else {
                    continue;
                };
                let kind = self
                    .input
                    .fields
                    .get(&name)
                    .and_then(|f| f.type_name.clone());
                if let Some(other) = self.field(other) {
                    same.push((name.clone(), other.clone()));
                    let as_other = self.input.fields.get(&other);
                    let as_other = as_other.and_then(|field| field.type_name.as_deref());
                    if keeps_key_distinctions(kind.as_deref(), as_other) {
                        self.rules.push(RowRule {
                            given: vec![name],
                            agreed: Arc::new(vec![other]),
                            not_none: false,
                            relied: Vec::new(),
                        });
                    }
                } else if let Some(constant) = self.constant(other, kind.as_deref()) {
                    if !constant.may_be_none {
                        self.present.insert(name.clone());
                    }
                    if let Expr::CapturedFieldExpr(read) = self.resolve(other, false)
                        && constant.type_name == kind
                    {
                        let read = captured_name(self.ast, read);
                        self.equal_outer.push((name.clone(), read));
                    }
                    self.fixed.insert(name);
                }
            }
        }
        // What has the value of a field that is not None is not None.
        loop {
            let before = self.present.len();
            for (name, other) in &same {
                if self.is_present(other) {
                    self.present.insert(name.clone());
                }
            }
            if self.present.len() == before {
                break;
            }
        }
    }

    /// The field that `test` compares with a number that is a level of grouping sets, and that number.
    fn numbered_value(&self, test: Expr) -> Option<(String, OneValue)> {
        let (left, right) = equality(self.ast, test)?;
        let number = |value: Expr| match value {
            Expr::LiteralExpr(id) => match &self.ast.get(id).value {
                LiteralValue::Int(value) => value.decimal_unlimited().parse().ok(),
                _ => None,
            },
            _ => None,
        };
        let (field, value) = match (number(left), number(right)) {
            (None, Some(value)) => (left, value),
            (Some(value), None) => (right, value),
            _ => return None,
        };
        Some((self.field(field)?, OneValue::Level(value)))
    }

    /// The value that `test` is True for, and which Bool it is there: `x`, `not x`, `x == True` or
    /// `x == False`.
    fn tested(&self, test: Expr) -> (Expr, bool) {
        let ast = self.ast;
        let constant = |value: Expr| match value {
            Expr::LiteralExpr(id) => match ast.get(id).value {
                LiteralValue::Bool(value) => Some(value),
                _ => None,
            },
            _ => None,
        };
        match test {
            Expr::UnaryExpr(id) if ast.get(id).operator == "not" => (ast.get(id).operand, false),
            Expr::ComparisonExpr(id) if ast.get(id).operator == "==" => {
                let sides = [ast.get(id).left, ast.get(id).right];
                match sides.map(constant) {
                    [None, Some(truth)] => (sides[0], truth),
                    [Some(truth), None] => (sides[1], truth),
                    _ => (test, true),
                }
            }
            test => (test, true),
        }
    }

    /// `value` is not None, nor is a part of it without which it would be.
    fn fill(&mut self, value: Expr) {
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            let value = self.resolve(value, false);
            let name = self.atom(value, false);
            if !self.present.insert(name) {
                continue;
            }
            if once::is_strict(self.ast, value) {
                pending.extend(child_expressions(self.ast, value));
            } else {
                pending.extend(self.or_none(value));
            }
        }
    }

    /// The `x` of `x if test else None`.
    fn or_none(&self, value: Expr) -> Option<Expr> {
        let Expr::ConditionalExpr(id) = value else {
            return None;
        };
        let node = self.ast.get(id);
        if self.is_none(node.when_false) {
            Some(node.when_true)
        } else {
            (self.is_none(node.when_true)).then_some(node.when_false)
        }
    }

    /// Where `x if test else None` has a value, that value is `x`.
    fn read_conditionals(&mut self) {
        let mut values: Vec<Expr> = (self.lets.values())
            .chain(self.outputs.values())
            .copied()
            .collect();
        let mut seen = HashSet::new();
        while let Some(value) = values.pop() {
            let value = self.resolve(value, false);
            let Some(shown) = self.or_none(value) else {
                continue;
            };
            if seen.insert(value) {
                let given = self.atom(value, false);
                let agreed = self.atom(shown, false);
                self.conditionals.insert(given.clone(), agreed.clone());
                self.rules.push(RowRule::conditional(given, agreed));
                values.push(shown);
            }
        }
    }

    /// A value that says what a field is, as `month + 12`, and the one name that inputs of a FULL JOIN
    /// have together, as `coalesce(a.region, b.region)`.
    fn read_computed(&mut self) {
        let order = self.order.map(|clause| &self.ast.get(clause).items);
        let order = order.into_iter().flatten();
        let values = (self.lets.values())
            .chain(self.outputs.values())
            .chain(self.group.iter().flatten())
            .chain(order.map(|item| &self.ast.get(*item).expression));
        let field = |node| Some((self.field(node)?, None));
        let (mut rules, mut merged) = (Vec::new(), HashMap::new());
        for value in values {
            let value = self.resolve(*value, false);
            match value {
                Expr::BinaryExpr(_) => rules.extend(self.shifted(value)),
                Expr::CallExpr(_) if !self.input.merged.is_empty() => {
                    if let Some(names) = computed::one_of(self.ast, value, &field) {
                        let names = names.into_iter().map(|(name, _)| name).collect();
                        merged.insert(names, self.atom(value, false));
                    }
                }
                _ => {}
            }
        }
        rules.extend((self.input.merged.iter()).filter_map(|key| key.rule(&merged)));
        self.rules.extend(rules);
    }

    /// Rows that agree on `value`, as `month + 12`, agree on the `Int` in it; where a parameter is
    /// added that may be None in the rows that WHERE keeps, only those that have a value.
    fn shifted(&self, value: Expr) -> Option<RowRule> {
        let value = self.resolve(value, false);
        let name = self.field(computed::unshifted(self.ast, value))?;
        let kind = self.input.fields.get(&name)?.type_name.as_deref();
        let may_be_none = |node| {
            matches!(node, Expr::ParameterRefExpr(id)
                if self.ast.get(id).nullability != Nullability::NotNull)
                && !self.is_present(&self.atom(node, false))
        };
        (kind == Some("Int")).then(|| RowRule {
            given: vec![self.atom(value, false)],
            agreed: Arc::new(vec![name]),
            not_none: any_expression(self.ast, vec![value], &may_be_none),
            relied: Vec::new(),
        })
    }

    /// Whether `expression` is None in every row.
    fn is_none(&self, expression: Expr) -> bool {
        match self.resolve(expression, false) {
            Expr::LiteralExpr(id) => matches!(self.ast.get(id).value, LiteralValue::None),
            value => self.nulls.contains(&self.atom(value, false)),
        }
    }

    /// The top-level `and` tests of `expression`, also through `let` names.
    fn tests(&self, expression: Expr) -> Vec<Expr> {
        let mut found = Vec::new();
        let mut pending = vec![expression];
        let mut seen = HashSet::new();
        while let Some(expression) = pending.pop() {
            for test in _and_tree(self.ast, expression) {
                let named = self.resolve(test, false);
                if named != test && seen.insert(named) {
                    pending.push(named);
                } else {
                    found.push(test);
                }
            }
        }
        found
    }

    /// What a name stands for: the value of a `let`, or where `outputs` that of a SELECT item; and
    /// what a call of a relationship does.
    fn resolve(&self, expression: Expr, outputs: bool) -> Expr {
        let (mut current, mut outputs) = (expression, outputs);
        let mut seen = HashSet::new();
        loop {
            if let Some(body) = self.calls.get(&current) {
                current = *body;
                continue;
            }
            let Expr::NameExpr(id) = current else { break };
            let name = &self.ast.get(id).name;
            let row = self.lets.get(name);
            // GROUP BY leaves the outputs as the first meaning of a name.
            let next = if !outputs {
                row
            } else if self.group.is_some() {
                self.outputs.get(name).or(row)
            } else {
                row.or_else(|| {
                    self.outputs
                        .get(name)
                        .filter(|_| self.direct_field(current).is_none())
                })
            };
            // An output may show the `let` of its own name.
            let Some(&next) = next.filter(|_| seen.insert((name, outputs))) else {
                break;
            };
            // Only a whole key names an output.
            outputs = false;
            current = next;
        }
        current
    }

    /// The field that an expression without `let` names reads.
    fn direct_field(&self, expression: Expr) -> Option<String> {
        match expression {
            Expr::NameExpr(id) => self.named(std::slice::from_ref(&self.ast.get(id).name)),
            Expr::DottedNameExpr(id) => self.named(&self.ast.get(id).parts),
            _ => None,
        }
    }

    /// The field that a name of these parts reads.
    fn named(&self, parts: &[String]) -> Option<String> {
        let fields = &self.input.fields;
        match parts {
            [name] if !self.joined => {
                (self.input.open || fields.contains_key(name)).then(|| name.clone())
            }
            [name] => {
                let field = self.bare().get(name.as_str());
                field.and_then(|field| field.map(str::to_owned))
            }
            [_, _] => {
                let written = parts.join(".");
                if self.joined {
                    return (self.input.open || fields.contains_key(&written)).then_some(written);
                }
                let name = written.strip_prefix(&row_of(&self.qualifier))?;
                (self.input.open || fields.contains_key(name)).then(|| name.to_owned())
            }
            _ => None,
        }
    }

    fn field(&self, expression: Expr) -> Option<String> {
        self.direct_field(self.resolve(expression, false))
    }

    /// The name of a value among those that rows may agree on: its field, or what computes it, so
    /// that an expression which repeats another one is the same value.
    fn atom(&self, expression: Expr, outputs: bool) -> String {
        let value = self.resolve(expression, outputs);
        if let Some(field) = self.direct_field(value) {
            return field;
        }
        if is_flag(self.ast, value) {
            let keys: Vec<String> = (child_expressions(self.ast, value).into_iter())
                .map(|key| self.atom(key, false))
                .collect();
            return flag_atom(&keys);
        }
        let mut pending = vec![(value, false)];
        while let Some((node, entered)) = pending.pop() {
            if self.values.borrow().contains_key(&node) {
                continue;
            }
            let operator = self.operator(node);
            let operands: Vec<Expr> = (operator.iter())
                .flat_map(|_| child_expressions(self.ast, node))
                .map(|operand| self.resolve(operand, false))
                .collect();
            if !entered {
                pending.push((node, true));
                pending.extend(operands.into_iter().map(|operand| (operand, false)));
                continue;
            }
            let own = |node: Expr| format!("#{}", node.raw().index());
            let mut values = self.values.borrow_mut();
            let name = match operator {
                None => own(node),
                Some(operator) => {
                    let names: Vec<String> = (operands.into_iter())
                        .map(|operand| {
                            (self.direct_field(operand))
                                .or_else(|| values.get(&operand).cloned())
                                .unwrap_or_else(|| own(operand))
                        })
                        .collect();
                    // One short name for each computation: the expansion of a chain of `let`
                    // names has no bound.
                    let mut computed = self.computed.borrow_mut();
                    computed
                        .entry(format!("{operator}({names:?})"))
                        .or_insert_with(|| own(node))
                        .clone()
                }
            };
            values.insert(node, name);
        }
        let values = self.values.borrow();
        values.get(&value).cloned().unwrap_or_default()
    }

    /// Whether the field `name` is None in no row of the relation.
    fn is_always(&self, name: &str) -> bool {
        (self.all.fields.get(name)).is_some_and(|field| !field.may_be_none)
    }

    /// The values that a `coalesce` can show: none behind the first that is `present`.
    fn coalesced(
        &self,
        call: Id<CallExpr>,
        outputs: bool,
        present: impl Fn(&str) -> bool,
    ) -> &'a [Expr] {
        let values = &self.ast.get(call).arguments;
        let last = |value: &Expr| present(&self.atom(*value, outputs));
        let shown = values.iter().position(last).map(|at| at + 1);
        values
            .get(..shown.unwrap_or(values.len()))
            .unwrap_or(values)
    }

    /// The names of the values that have one value where `key` has: its own, and that of the `Int`
    /// that a `coalesce` shows in every row.
    fn told(&self, key: Expr, outputs: bool) -> Vec<String> {
        let own = self.atom(key, outputs);
        let value = self.resolve(key, outputs);
        let outputs = outputs && value == key;
        let shown = match value {
            Expr::CallExpr(id) if _callee_name(self.ast, id) == "coalesce" => {
                match self.coalesced(id, outputs, |name| self.is_present(name)) {
                    [value] => Some(self.atom(*value, outputs)),
                    _ => None,
                }
            }
            _ => None,
        };
        let shown = shown.filter(|name| {
            let kind = self.input.fields.get(name).map(|field| &field.type_name);
            kind.is_some_and(|kind| kind.as_deref() == Some("Int"))
        });
        [own].into_iter().chain(shown).collect()
    }

    /// What a pure expression does with its operands; `None` for one that equals only itself.
    fn operator(&self, node: Expr) -> Option<String> {
        let ast = self.ast;
        Some(match node {
            Expr::LiteralExpr(_) if self.bindings.is_some_and(|b| b.slots.contains(&node)) => {
                return None;
            }
            Expr::LiteralExpr(id) => format!("{:?}", ast.get(id).value),
            Expr::ParameterRefExpr(id) => format!("parameter {}", ast.get(id).name),
            Expr::CapturedFieldExpr(id) => {
                let read = ast.get(id);
                format!("capture {}.{}", read.capture, read.field)
            }
            Expr::DottedNameExpr(id) => format!("name {}", ast.get(id).parts.join(".")),
            Expr::CallExpr(id) if ast.get(id).aggregate_order_by.is_empty() => {
                match ast.get(id).callee {
                    NameOrDotted::NameExpr(name) => format!("call {}", ast.get(name).name),
                    NameOrDotted::DottedNameExpr(name) => {
                        format!("call {}", ast.get(name).parts.join("."))
                    }
                }
            }
            Expr::UnaryExpr(id) => ast.get(id).operator.clone(),
            Expr::BinaryExpr(id) => ast.get(id).operator.clone(),
            Expr::ComparisonExpr(id) => ast.get(id).operator.clone(),
            Expr::ConditionalExpr(_) => "if".to_owned(),
            Expr::BetweenExpr(_) => "between".to_owned(),
            Expr::MembershipExpr(id) if ast.get(id).negated => "not in".to_owned(),
            Expr::MembershipExpr(_) => "in".to_owned(),
            Expr::IsNullExpr(id) if ast.get(id).negated => "is not None".to_owned(),
            Expr::IsNullExpr(_) => "is None".to_owned(),
            Expr::CastExpr(id) => {
                format!("cast {}", _type_expression_text(ast, ast.get(id).target))
            }
            _ => return None,
        })
    }

    /// The constant that `expression` is, if a field of type `kind` that equals it has one value.
    fn constant(&self, expression: Expr, kind: Option<&str>) -> Option<RowFieldFact> {
        let resolve = |expression| self.resolve(expression, false);
        constant(
            self.ast,
            expression,
            kind,
            &resolve,
            self.captured,
            &mut HashMap::new(),
        )
        .filter(|constant| fixes(kind, constant.type_name.as_deref()))
    }

    fn is_present(&self, name: &str) -> bool {
        self.present.contains(name)
            || (self.input.fields.get(name)).is_some_and(|field| !field.may_be_none)
    }

    fn close<'b>(
        &self,
        rules: impl Iterator<Item = &'b RowRule> + Clone,
        given: impl IntoIterator<Item = String>,
    ) -> Closure<'b>
    where
        'a: 'b,
    {
        let inputs = self
            .input
            .input_keys
            .as_deref()
            .filter(|_| self.sets.is_empty());
        let rules = rules.chain(inputs.into_iter().flatten());
        let closure = close(rules, |name| self.is_present(name), given);
        // Keep the original proof and its source declarations whenever it suffices.
        if !closure.knows(ROW)
            && let Some(details) = self.details
        {
            // Only on detail rows can a match restore a required field:
            // a subtotal may still replace the same field with None.
            let mut present = details.observed(self);
            if let Some(inputs) = &details.optional {
                inputs.restore(&mut present);
            }
            let rules = details.columns.values().chain(details.rules.iter());
            // A present position cannot establish the guard on a visible copy.
            return extend_closure(closure, rules, |name| {
                present.contains(name) || self.present.contains(name)
            });
        }
        closure
    }

    /// The names whose agreement makes rows agree on the value of `expression`, if they do.
    /// Where `outputs` a name may be that of a SELECT item, and with `moved` a window's own value
    /// counts as what it reads.
    fn agreed(
        &self,
        expression: Expr,
        outputs: bool,
        closure: &Closure<'_>,
        moved: bool,
    ) -> Option<Vec<String>> {
        let ast = self.ast;
        let mut needed = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![(expression, outputs)];
        while let Some((written, outputs)) = pending.pop() {
            let node = self.resolve(written, outputs);
            let outputs = outputs && node == written;
            if !seen.insert((node, outputs)) {
                continue;
            }
            let atom = self.atom(node, false);
            if closure.knows(&atom) {
                needed.push(atom);
                continue;
            }
            // One row has one value of each of its fields.
            if let Some(field) = self.direct_field(node) {
                let row = match field.split_once('.') {
                    Some((binding, _)) if self.joined => row_of(binding),
                    _ => ROW.to_owned(),
                };
                let row = [row, ROW.to_owned()].into_iter();
                needed.push(row.into_iter().find(|row| closure.knows(row))?);
                continue;
            }
            match node {
                Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_) | Expr::CapturedFieldExpr(_) => {}
                Expr::DottedNameExpr(_) if self.is_enum_member(node) => {}
                Expr::WindowExpr(window) if moved || !self.walks(window) => {
                    let mut reads = self.window_reads(window);
                    if !moved && self.shares_all(window) {
                        reads.drain(..ast.get(ast.get(window).call).arguments.len());
                    }
                    pending.extend(reads.into_iter().map(|key| (key, false)));
                }
                _ if self.reads.contains_key(&node) => {
                    for (input, field) in &self.reads[&node] {
                        let name = if self.joined {
                            format!("{input}.{field}")
                        } else {
                            field.clone()
                        };
                        if !closure.knows(&name) {
                            return None;
                        }
                        needed.push(name);
                    }
                }
                _ if is_opaque(node)
                    || is_flag(ast, node)
                    || semantic_aggregate_call_name(ast, node).is_some() =>
                {
                    return None;
                }
                Expr::CallExpr(id) if _callee_name(ast, id) == "coalesce" => {
                    let shown = self
                        .coalesced(id, outputs, |name| self.is_present(name))
                        .iter();
                    pending.extend(shown.map(|value| (*value, outputs)));
                }
                _ => {
                    let children = child_expressions(ast, node).into_iter();
                    pending.extend(children.map(|child| (child, outputs)));
                }
            }
        }
        Some(needed)
    }

    /// Without an error a dotted name that names no input is an enum's member.
    fn is_enum_member(&self, expression: Expr) -> bool {
        let Some(written) = joined_name(self.ast, expression) else {
            return false;
        };
        let owner = written.split('.').next().unwrap_or_default();
        !self.input.open
            && if self.joined {
                let row = row_of(owner);
                !(self.input.fields.keys()).any(|field| field.starts_with(&row))
            } else {
                owner != self.qualifier
            }
    }

    /// The partition and order keys of a window, also those of a window that it names.
    fn specification(&self, window: Id<WindowExpr>) -> (Vec<Expr>, Vec<Id<OrderItem>>) {
        let mut partition = Vec::new();
        let mut order = Vec::new();
        for spec in self.specs(window) {
            let spec = self.ast.get(spec);
            if partition.is_empty() {
                partition.clone_from(&spec.partition_by);
            }
            if order.is_empty() {
                order.clone_from(&spec.order_by);
            }
        }
        (partition, order)
    }

    /// The order in which a window takes its rows, by the columns that a project's SQL writes: a
    /// `let` has one beside that of its field, and so has each key that is an expression.
    fn taken(&self, window: Id<WindowExpr>) -> (Vec<String>, Vec<(String, bool, NullOrder)>) {
        let (partition, order) = self.specification(window);
        let column = |key: Expr| {
            let field = self.direct_field(key).or_else(|| written(self.ast, key));
            let field = field.unwrap_or_else(|| format!("#{}", key.raw().index()));
            match self.sorts_anew(key) && !self.is_running(window) {
                true => format!("{field} #{}", window.raw().index()),
                false => field,
            }
        };
        let order = order.iter().map(|item| {
            let item = self.ast.get(*item);
            let descending = item.direction.as_deref() == Some("desc");
            (column(item.expression), descending, item.null_order())
        });
        (partition.into_iter().map(column).collect(), order.collect())
    }

    /// Whether SQLite gives a window the frame of all rows up to its own one, and so computes it in
    /// one pass with each other one over the same keys.
    fn is_running(&self, window: Id<WindowExpr>) -> bool {
        use WindowFrameBoundKind::{CurrentRow, UnboundedPreceding};
        match self.ast.get(window).identity.name.as_str() {
            "row_number" | "lag" => true,
            "ntile" | "lead" | "rank" | "dense_rank" | "percent_rank" | "cume_dist" => false,
            _ => {
                let running = (WindowFrameUnit::Rows, [UnboundedPreceding, CurrentRow]);
                self.frame(window) == Some(running)
                    && self.exclusion(window) == AuthoredWindowFrameExclusion::Omitted
            }
        }
    }

    /// Whether SQLite sorts again for each window with `key` but those of one frame: it does not
    /// see that two orders are one where they name a collation, as a project's SQL does for a Text,
    /// a Date and a Timestamp.
    fn sorts_anew(&self, key: Expr) -> bool {
        let field = self.direct_field(self.resolve(key, self.group.is_some()));
        let field = field.and_then(|name| self.input.fields.get(&name));
        let kind = field.and_then(|field| field.type_name.as_deref());
        let plain = matches!(
            kind,
            Some("Bool" | "Int" | "Float" | "Decimal" | "Duration")
        );
        self.input.sqlite && !plain
    }

    /// The specification that a window writes, then that of each window it names.
    fn specs(&self, window: Id<WindowExpr>) -> Vec<Id<pietto_ast::ast_nodes::WindowSpec>> {
        let window = self.ast.get(window);
        let mut specs = vec![window.spec];
        let mut base = window.base;
        let mut seen = HashSet::new();
        while let Some(reference) = base {
            let name = &self.ast.get(reference).name;
            let Some(named) = self.windows.get(name).filter(|_| seen.insert(name)) else {
                break;
            };
            specs.extend(self.ast.get(*named).spec);
            base = self.ast.get(*named).base;
        }
        specs
    }

    /// Every value that a window reads, its arguments first.
    fn window_reads(&self, window: Id<WindowExpr>) -> Vec<Expr> {
        let (partition, order) = self.specification(window);
        let call = self.ast.get(self.ast.get(window).call);
        (call.arguments.iter().copied())
            .chain(partition)
            .chain(order.iter().map(|item| self.ast.get(*item).expression))
            // Over groups a window reads the outputs by their names.
            .map(|key| self.resolve(key, self.group.is_some()))
            .collect()
    }

    /// Whether rows that tie may get different values from a window: it numbers or walks single
    /// rows, or its frame counts them.
    fn walks(&self, window: Id<WindowExpr>) -> bool {
        match self.ast.get(window).identity.name.as_str() {
            "rank" | "dense_rank" | "percent_rank" | "cume_dist" => false,
            "row_number" | "ntile" | "lag" | "lead" => true,
            _ => self.splits_ties(window),
        }
    }

    /// Whether the rows that tie may change a window's values: it walks them, or picks one.
    fn is_ordered(&self, window: Id<WindowExpr>) -> bool {
        self.walks(window) || self.picks(window)
    }

    fn picks(&self, window: Id<WindowExpr>) -> bool {
        matches!(
            self.ast.get(window).identity.name.as_str(),
            "first_value" | "last_value" | "nth_value"
        )
    }

    /// Whether a window that does not walk rows has one value for all the rows that tie, whatever
    /// its arguments are in each: it reads one frame of them, and leaves none out.
    fn shares_all(&self, window: Id<WindowExpr>) -> bool {
        !self.picks(window)
            && matches!(
                self.exclusion(window),
                AuthoredWindowFrameExclusion::Omitted | AuthoredWindowFrameExclusion::NoOthers
            )
    }

    fn exclusion(&self, window: Id<WindowExpr>) -> AuthoredWindowFrameExclusion {
        (self.authored_frame(window)).map_or(AuthoredWindowFrameExclusion::Omitted, |frame| {
            frame.exclusion
        })
    }

    /// The frame that a window writes or takes from one it names.
    fn authored_frame(&self, window: Id<WindowExpr>) -> Option<&'a AuthoredWindowFrame> {
        (self.specs(window).into_iter())
            .map(|spec| self.ast.get(self.ast.get(spec).frame))
            .find(|frame| frame.kind != AuthoredWindowFrameKind::Omitted)
    }

    /// The unit and the bounds of `authored_frame`.
    fn frame(
        &self,
        window: Id<WindowExpr>,
    ) -> Option<(WindowFrameUnit, [WindowFrameBoundKind; 2])> {
        let ast = self.ast;
        let frame = self.authored_frame(window)?;
        let kind = |bound: Option<Id<WindowFrameBound>>| {
            bound.map_or(WindowFrameBoundKind::CurrentRow, |bound| {
                ast.get(bound).kind
            })
        };
        Some((frame.unit?, [kind(frame.start), kind(frame.end)]))
    }

    /// Whether rows that tie may have different frames: ROWS counts single rows.
    fn splits_ties(&self, window: Id<WindowExpr>) -> bool {
        use WindowFrameBoundKind::{CurrentRow, UnboundedFollowing, UnboundedPreceding};
        let Some((WindowFrameUnit::Rows, bounds)) = self.frame(window) else {
            return false;
        };
        match bounds {
            [UnboundedPreceding, UnboundedFollowing] => false,
            // Without the tie itself, all rows before it, or after it.
            [UnboundedPreceding | CurrentRow, CurrentRow] | [CurrentRow, UnboundedFollowing] => {
                self.exclusion(window) != AuthoredWindowFrameExclusion::Group
            }
            _ => true,
        }
    }

    /// Whether a window takes the least or greatest value of a frame that holds its own row, and
    /// this is one value for rows that tie and share its argument: the frame holds all rows up to
    /// its own, or from it on; or the extreme is the first or the last value of the frame, since
    /// the argument is the first key of the order, and that end of the frame is the row itself or
    /// an end of the partition.
    fn runs_extreme(&self, window: Id<WindowExpr>) -> bool {
        use AuthoredWindowFrameExclusion::{NoOthers, Omitted, Ties};
        use WindowFrameBoundKind::{
            CurrentRow, OffsetFollowing, OffsetPreceding, UnboundedFollowing, UnboundedPreceding,
        };
        let call = self.ast.get(window);
        let least = call.identity.name == "min";
        let (true, Some((_, [start, end])), [argument]) = (
            (least || call.identity.name == "max")
                && [Omitted, NoOthers, Ties].contains(&self.exclusion(window)),
            self.frame(window),
            self.ast.get(call.call).arguments.as_slice(),
        ) else {
            return false;
        };
        let (starts, ends) = (
            [UnboundedPreceding, CurrentRow].contains(&start),
            [CurrentRow, UnboundedFollowing].contains(&end),
        );
        if starts && ends {
            return true;
        }
        let (_, order) = self.specification(window);
        let Some(key) = order.first().map(|item| self.ast.get(*item)) else {
            return false;
        };
        let outputs = self.group.is_some();
        let value = self.atom(*argument, outputs);
        let first = least != (key.direction.as_deref() == Some("desc"));
        self.atom(key.expression, outputs) == value
            // None is no extreme: it stands at the other end.
            && (self.is_present(&value) || first == (key.null_order() == NullOrder::Last))
            && (if first {
                starts && [CurrentRow, OffsetFollowing].contains(&end)
            } else {
                ends && [CurrentRow, OffsetPreceding].contains(&start)
            })
    }

    /// What makes a window give all the rows that tie one value: they agree on the value that it
    /// picks from one frame of them, or on that whose running extreme it takes.
    fn picks_one_value(
        &self,
        window: Id<WindowExpr>,
        closure: &Closure<'_>,
    ) -> Option<Vec<String>> {
        let picks = self.picks(window) && !self.splits_ties(window);
        if !picks && !self.runs_extreme(window) {
            return None;
        }
        let arguments = &self.ast.get(self.ast.get(window).call).arguments;
        let needed: Option<Vec<_>> = (arguments.iter())
            .map(|value| self.agreed(*value, self.group.is_some(), closure, false))
            .collect();
        needed.map(|names| names.concat())
    }

    /// Every window whose value the relation uses, in source order.
    fn used_windows(&self) -> &[Id<WindowExpr>] {
        self.used.get_or_init(|| {
            #[cfg(feature = "forge-counters")]
            crate::forge_counters::hit("semantic.total_order.used_windows");
            let mut found = Vec::new();
            let mut seen = HashSet::new();
            let mut pending: Vec<Expr> =
                self.outputs.values().copied().chain(self.qualify).collect();
            pending.extend(self.order_keys().iter().map(|(key, _)| *key));
            while let Some(node) = pending.pop() {
                let node = self.resolve(node, false);
                if !seen.insert(node) {
                    continue;
                }
                if let Expr::WindowExpr(window) = node {
                    found.push(window);
                }
                pending.extend(child_expressions(self.ast, node));
            }
            found.sort_by_key(|window| {
                let span = &self.ast.get(*window).span;
                (span.line, span.column)
            });
            found
        })
    }

    /// The keys of the relation's ORDER BY, with the names of their values.
    /// As [`Self::agreed`], for the output `value` of a relation, named `atom`. Over several sets it
    /// is one key, an aggregate or a flag. What a key reads computes it only where each set with
    /// the key has all of that too, and its flag tells those sets from the others.
    fn agreed_group(
        &self,
        value: Expr,
        atom: &String,
        closure: &Closure<'_>,
    ) -> Option<Vec<String>> {
        let mut needed = self.agreed(value, false, closure, false)?;
        if self.sets.is_empty() || needed.contains(atom) {
            return Some(needed);
        }
        let keys = self.group.iter().flatten();
        let keys: Vec<String> = keys.map(|key| self.atom(*key, false)).collect();
        let place = |name: &String| keys.iter().position(|key| key == name);
        let own = place(atom)?;
        let read: Vec<usize> = needed.iter().map(place).collect::<Option<_>>()?;
        let (with, without): (Vec<_>, Vec<_>) =
            (self.sets.iter()).partition(|set| set.contains(&own));
        if !(with.iter()).all(|set| read.iter().all(|key| set.contains(key))) {
            return None;
        }
        if !without.is_empty() {
            let flag = flag_atom(std::slice::from_ref(atom));
            closure.knows(&flag).then(|| needed.push(flag))?;
        }
        Some(needed)
    }

    fn order_keys(&self) -> Vec<(Expr, String)> {
        let items = self.order.map(|clause| &self.ast.get(clause).items);
        (items.into_iter().flatten())
            .map(|item| {
                let key = self.ast.get(*item).expression;
                if let Some(place) = self.bindings.and_then(|b| b.selected.get(item))
                    && let Some((_, value)) = self.outputs.get_index(*place)
                {
                    return (key, self.atom(*value, false));
                }
                (key, self.atom(key, true))
            })
            .collect()
    }

    /// Whether the relation is one row over all of its input.
    fn is_total(&self) -> bool {
        let aggregate = |node: &Expr| {
            let mut pending = vec![*node];
            let mut seen = HashSet::new();
            while let Some(node) = pending.pop() {
                let node = self.resolve(node, false);
                if semantic_aggregate_call_name(self.ast, node).is_some() {
                    return true;
                }
                if seen.insert(node) {
                    pending.extend(child_expressions(self.ast, node));
                }
            }
            false
        };
        self.group.is_none() && self.outputs.values().any(aggregate)
    }

    /// The rules of the rows after the windows: `row_number` names one row of its partition.
    fn numbered(&self, windows: &[Id<WindowExpr>]) -> Vec<RowRule> {
        (windows.iter())
            .filter(|window| self.ast.get(**window).identity.name == "row_number")
            .map(|window| {
                let (partition, _) = self.specification(*window);
                let own = Expr::WindowExpr(*window);
                let given = (partition.iter())
                    .map(|key| self.atom(*key, self.group.is_some()))
                    .chain([self.atom(own, false)]);
                RowRule::key(given.collect(), false, Vec::new())
            })
            .collect()
    }

    /// The values that QUALIFY, and `more` tests of the rows after it, fix.
    fn qualified(&self, more: &[Expr]) -> Vec<String> {
        (self.qualify.iter().chain(more))
            .flat_map(|test| self.tests(*test))
            .filter_map(|test| alike(self.ast, test))
            .flat_map(|(left, right)| [(left, right), (right, left)])
            .filter(|(side, other)| {
                matches!(self.resolve(*side, true), Expr::WindowExpr(window)
                    if self.ast.get(window).identity.name == "row_number")
                    && self.constant(*other, Some("Int")).is_some()
            })
            .map(|(side, _)| self.atom(side, true))
            .collect()
    }

    /// The proof of each site, and the relation's own rows.
    #[must_use]
    pub fn proofs(&self, fields: IndexMap<String, RowFieldFact>) -> (Vec<OrderProof>, RowFacts) {
        let ast = self.ast;
        let windows = self.used_windows();
        let mut proofs: Vec<OrderProof> = Vec::new();
        self.aggregate_proofs(&mut proofs);
        self.window_proofs(windows, &mut proofs);

        let mut rules = self.row_rules();
        rules.extend(self.numbered(windows));
        let mut fixed = self.fixed.clone();
        if !self.sets.is_empty() {
            // What holds for the rows does not for a total over them, which has None there.
            fixed.clear();
        }
        fixed.extend(self.qualified(&[]));
        let mut at_most = self.input.at_most;
        if !self.sets.is_empty() {
            let sets = i64::try_from(self.sets.len()).unwrap_or(i64::MAX);
            at_most = at_most.map(|most| most.max(1).saturating_mul(sets));
        }
        if self.is_total() {
            at_most = Some(1);
        }
        if let Some(clause) = self.limit
            && let Some((_, count)) = resolved_limit(ast, ast.get(clause).expression)
        {
            // A parameter may cut any input of two or more rows, but gives no new bound.
            let can_cut = match count {
                Some(n) => n > 0 && n < at_most.unwrap_or(i64::MAX),
                None => at_most.is_none_or(|most| most > 1),
            };
            if can_cut {
                let given = (self.order_keys().into_iter()).map(|(_, name)| name);
                let closure = self.close(rules.iter(), given.chain(fixed.iter().cloned()));
                let needed = self
                    .agreed_outputs(&closure)
                    .or_else(|| whole_row(&closure));
                proofs.push(OrderProof {
                    site: OrderSite::Limit(clause),
                    keys: match needed {
                        Some(needed) => Ok(closure.relied(needed)),
                        None => Err(self.limit_refusal(clause, count, &rules, &closure, &fields)),
                    },
                    tied: false,
                });
            }
            if let Some(count) = count {
                at_most = Some(at_most.map_or(count, |most| most.min(count)));
            }
        }
        let outer = self.captured.keys().map(|read| captured_name(ast, *read));
        let nulls = self
            .outputs
            .iter()
            .filter(|(_, value)| self.is_none(**value));
        let private = of_definition!(ast, self.definition, |node| is_window_stage(&node.name));
        let written = (self.outputs.iter().filter(|_| private))
            .filter_map(|(name, value)| {
                let flag = is_flag(ast, *value).then(|| expression_text(ast, *value, None));
                let text = written(ast, *value).or_else(|| flag.flatten())?;
                Some((name.clone(), text))
            })
            .filter(|(_, text)| !text.starts_with(INLINE_WINDOW_KEY));
        // A later filter may supply the remaining fields of a composite key. Grouping
        // sets can put None back into a field that the input filter proved present.
        let present = self
            .outputs
            .iter()
            .filter(|_| self.sets.is_empty() && !self.present.is_empty())
            .filter(|(_, value)| {
                self.field(**value)
                    .is_some_and(|field| self.present.contains(&field))
            })
            .map(|(name, _)| name.clone())
            .collect();
        let mut rows = RowFacts {
            present,
            details: self.group_details(),
            fields,
            open: self.input.open,
            sqlite: self.input.sqlite,
            outer: outer.collect(),
            nulls: nulls.map(|(name, _)| name.clone()).collect(),
            written: written.collect(),
            groups: if private {
                self.group_keys()
            } else {
                Vec::new()
            },
            ..RowFacts::default()
        };
        self.output_rules(&rules, &fixed, &mut rows);
        (proofs, rows.at_most(at_most))
    }

    /// A detail group contains all grouping keys. Where they include a
    /// complete source key, two different groups cannot share that key.
    fn group_details(&self) -> Option<Arc<GroupDetails>> {
        if self.sets.len() < 2 {
            return None;
        }
        let mut places = HashMap::new();
        for (place, &key) in self.group.as_ref()?.iter().enumerate() {
            if places.insert(self.field(key)?, place).is_some() {
                return None;
            }
        }
        let mut seen = HashSet::new();
        let mut others = Vec::new();
        for set in &self.sets {
            if !set.is_sorted_by(|a, b| a < b)
                || set.last().is_some_and(|place| *place >= places.len())
                || !seen.insert(set)
            {
                return None;
            }
            if set.len() < places.len() {
                others.push(set.clone());
            }
        }
        if others.len() + 1 != self.sets.len() {
            return None;
        }

        let guarded = where_not_none_reads(self.ast, &self.definition, &self.lets, &|value| {
            self.atom(value, false)
        });
        // Neither an authored name nor an expression atom (# followed by
        // digits) can name a position in this private detail proof.
        let positions: Vec<_> = (0..places.len())
            .map(|place| Arc::new(vec![format!("#group{place}")]))
            .collect();
        // A new set of flags describes only this grouping. Its input must
        // already exclude all earlier subtotals before we can reuse a key.
        let earlier = self
            .input
            .details
            .as_deref()
            .filter(|details| !self.joined && details.remaining(self).next().is_none());
        let mut copies = HashMap::new();
        let mut shown = IndexMap::new();
        let mut columns = IndexMap::new();
        let mut fields = HashMap::new();
        let mut flags = HashMap::new();
        let mut present = HashSet::new();
        for (name, &value) in self.outputs.iter() {
            if let Some(field) = self.field(value)
                && let Some(&place) = places.get(&field)
            {
                // A key nullable in the input still needs its grouping flag
                // to distinguish a total from an ordinary NULL group.
                if self.input.is_present(&field) || guarded.contains(&field) {
                    fields.insert(name.clone(), place);
                }
                let mut position = positions.get(place)?;
                let mut required = self.is_present(&field);
                if let Some(details) = earlier
                    && let Some(column) = details.columns.get(&field)
                    && !column.not_none
                {
                    // Direct copies agree in the detail set, even when the
                    // new grouping can omit them in different subtotals.
                    let original = column.agreed.first()?;
                    position = *copies.entry(original).or_insert(position);
                    required |= details.present.contains(original);
                }
                let slot = position.first()?;
                if required {
                    present.insert(slot.clone());
                }
                columns.insert(name.clone(), GroupDetails::column(name, position, false));
                shown.insert(field, slot);
            } else if is_flag(self.ast, value) {
                let keys = child_expressions(self.ast, value)
                    .into_iter()
                    .map(|key| places.get(&self.field(key)?).copied())
                    .collect::<Option<Vec<_>>>()?;
                flags.insert(name.clone(), keys);
            }
        }
        if fields.is_empty() && flags.is_empty() {
            return None;
        }
        let mut rules = Vec::new();
        for rule in self.input.rules.iter().filter(|rule| rule.is_key()) {
            let given = rule
                .given
                .iter()
                .map(|name| shown.get(name).copied().cloned());
            if let Some(given) = given.collect::<Option<Vec<_>>>() {
                if rules.len() == KEY_NAMES {
                    return None;
                }
                rules.push(RowRule::key(given, rule.not_none, rule.relied.clone()));
            }
        }
        let joined = if self.joined {
            self.rules.as_slice()
        } else {
            &[]
        };
        let inputs = self
            .input
            .input_keys
            .as_deref()
            .map_or(&[][..], Vec::as_slice);
        if let Some(keys) = projected_inputs(joined, inputs, &shown, &HashMap::new()) {
            // The final rule requires all the input identities together.
            if rules.len() + keys.len() > KEY_NAMES + 1 {
                return None;
            }
            rules.extend(keys.iter().cloned());
        }
        if let Some(details) = earlier {
            // Only a complete key transfers. A rule naming one JOIN input
            // alone cannot identify the group.
            let mut inherited = Vec::new();
            for rule in details.rules.iter().filter(|rule| rule.is_key()) {
                let given = rule
                    .given
                    .iter()
                    .map(|name| copies.get(name)?.first().cloned());
                if let Some(given) = given.collect::<Option<Vec<_>>>() {
                    let key = RowRule::key(given, rule.not_none, rule.relied.clone());
                    if !rules.contains(&key) {
                        inherited.push(key);
                    }
                }
            }
            if rules.len() + inherited.len() <= KEY_NAMES {
                rules.extend(inherited);
            }
        }
        if rules.is_empty() {
            return None;
        }
        let optional = self.input.optional.as_deref().and_then(|inputs| {
            inputs.project(shown.iter().map(|(field, &slot)| (slot, field, true)))
        });
        Some(Arc::new(GroupDetails {
            others: Arc::new(others),
            fields,
            flags,
            columns,
            masks: HashMap::new(),
            present,
            optional,
            rules: Arc::new(rules),
        }))
    }

    /// The keys of `RowFacts::groups` for the rows of this private relation.
    fn group_keys(&self) -> Vec<(String, Option<String>)> {
        let own = (self.group.iter().flatten())
            .map(|key| (written(self.ast, *key), self.atom(*key, false)))
            // A total has None for what WHERE fixes.
            .filter(|(_, name)| !self.sets.is_empty() || !self.fixed.contains(name))
            .map(|(text, name)| Some((text?, Some(name))));
        let flags = self.flags.iter().map(|(key, flag)| {
            let key = written(self.ast, *key)?;
            Some((flag_atom(&[key]), Some(flag.clone())))
        });
        let own = own.chain(flags);
        let below = self.input.groups.iter().cloned().map(Some);
        let keys: Option<Vec<_>> = own.chain(below).collect();
        let selected = &self.names()[0];
        (keys.into_iter().flatten())
            .map(|(text, name)| (text, name.and_then(|name| selected.get(&name).cloned())))
            .collect()
    }

    fn row_rules(&self) -> Vec<RowRule> {
        let rows = self.rules.iter().filter(|_| self.sets.is_empty());
        rows.chain(&self.grouped).cloned().collect()
    }

    /// See [`keys_of_groups`].
    fn keys_of_groups(&self) -> Vec<GroupKeys> {
        keys_of_groups(
            self.ast,
            self.group.as_deref().unwrap_or_default(),
            &self.sets,
        )
    }

    fn agreed_outputs(&self, closure: &Closure<'_>) -> Option<Vec<String>> {
        let agreed: Option<Vec<_>> = (self.outputs.values())
            .map(|value| self.agreed(*value, false, closure, false))
            .collect();
        agreed.map(|names| names.concat())
    }

    fn window_proofs(&self, windows: &[Id<WindowExpr>], proofs: &mut Vec<OrderProof>) {
        let rules = self.row_rules();
        let closures: Vec<_> = (windows.iter())
            .filter(|window| self.is_ordered(**window))
            .map(|window| {
                let (partition, order) = self.specification(*window);
                let keys = (order.iter()).map(|item| self.ast.get(*item).expression);
                let given = (partition.into_iter().chain(keys))
                    .map(|key| self.atom(key, self.group.is_some()));
                (
                    *window,
                    self.close(rules.iter(), given.chain(self.fixed.iter().cloned())),
                )
            })
            .collect();
        let own = |window: Id<WindowExpr>, closure: &Closure<'_>| {
            whole_row(closure).or_else(|| self.picks_one_value(window, closure))
        };
        // Two windows may each take the rows that tie in another order. A database sorts once where
        // all windows write one order, but SQLite where the order names a collation and their frames
        // are not one; with another between them, SQLite sorts anew, and its worker threads turn the
        // rows that tie.
        let tied = closures
            .iter()
            .filter(|(window, closure)| own(*window, closure).is_none());
        let mut orders: Vec<_> = windows.iter().map(|window| self.taken(*window)).collect();
        orders.dedup();
        let others = tied.count() > 1 && orders.len() > 1;
        for (window, closure) in &closures {
            let needed = own(*window, closure);
            let tied = needed.is_none();
            let needed = needed.or_else(|| {
                if others {
                    return None;
                }
                let read: Option<Vec<_>> = (self.outputs.values().map(|value| (*value, false)))
                    .chain(self.qualify.map(|test| (test, true)))
                    .chain(self.order_keys().into_iter().map(|(key, _)| (key, true)))
                    .map(|(value, outputs)| self.agreed(value, outputs, closure, true))
                    .collect();
                read.map(|names| names.concat())
            });
            proofs.push(OrderProof {
                site: OrderSite::Window(*window),
                keys: match needed {
                    Some(needed) => Ok(closure.relied(needed)),
                    None => Err(self.window_refusal(*window, &rules, closure, others)),
                },
                tied,
            });
        }
    }

    /// The order of each `string_agg`: the rows that tie in it must have one value and delimiter.
    fn aggregate_proofs(&self, proofs: &mut Vec<OrderProof>) {
        let ast = self.ast;
        let mut seen = HashSet::new();
        let mut pending: Vec<Expr> = self.outputs.values().rev().copied().collect();
        while let Some(node) = pending.pop() {
            let node = self.resolve(node, false);
            if !seen.insert(node) {
                continue;
            }
            let Expr::CallExpr(call) = node else {
                pending.extend(child_expressions(ast, node).into_iter().rev());
                continue;
            };
            let order = &ast.get(call).aggregate_order_by;
            let name = semantic_aggregate_call_name(ast, node);
            if name.as_deref() != Some(STRING_AGGREGATE_NAME) || order.is_empty() {
                pending.extend(child_expressions(ast, node).into_iter().rev());
                continue;
            }
            let order_keys = order.iter().map(|item| ast.get(*item).expression);
            let shifted: Vec<RowRule> = (order_keys.clone())
                .filter_map(|key| self.shifted(key))
                .collect();
            for group in self.keys_of_groups() {
                let given = (order_keys.clone())
                    .chain(group.keys.iter().copied())
                    .map(|key| self.atom(key, false));
                let rules = self.rules.iter().chain(&shifted);
                let closure = self.close(rules, given.chain(self.fixed.iter().cloned()));
                let read: Option<Vec<_>> = (ast.get(call).arguments.iter())
                    .map(|value| self.agreed(*value, false, &closure, false))
                    .collect();
                let needed = read
                    .map(|names| names.concat())
                    .or_else(|| whole_row(&closure));
                let refused = needed.is_none();
                proofs.push(OrderProof {
                    site: OrderSite::Aggregate(call),
                    keys: match needed {
                        Some(needed) => Ok(closure.relied(needed)),
                        None => {
                            let missing = self.missing(&self.rules, &closure, false);
                            Err(group.named(refusal(
                                ast,
                                node.raw(),
                                "PIE-S2104",
                                &format!(
                                    "Rows that tie on {} can change the text that `string_agg` \
                                 returns: the order ends in no unique key of its rows",
                                    self.order_text(order),
                                ),
                                &format!("{missing}, or order by the value itself"),
                            )))
                        }
                    },
                    tied: false,
                });
                // One refusal says enough.
                if refused {
                    break;
                }
            }
        }
    }

    /// The rules of the outputs: each rule whose given values they show, what the shown values
    /// compute, and their own key.
    fn output_rules(&self, rules: &[RowRule], fixed: &IndexSet<String>, rows: &mut RowFacts) {
        let values: Vec<(&String, Expr, String)> = (self.outputs.iter())
            .map(|(name, value)| (name, *value, self.atom(*value, false)))
            .collect();
        let mut shown: IndexMap<String, &String> = IndexMap::new();
        for (name, _, atom) in &values {
            shown.entry(atom.clone()).or_insert(name);
        }
        // Where `not_none`, of the rows without None in `given` alone; by `declared` keys or not.
        let plain = HashSet::new();
        let inherited: Vec<_> = self
            .input
            .if_present
            .iter()
            .filter(|(name, _)| self.sets.is_empty() && !self.is_present(name))
            .map(|(name, field)| RowRule::conditional(name.clone(), field.clone()))
            .collect();
        let lead = |given: &[String], not_none: bool, declared: bool, implied: &HashSet<&str>| {
            let filled = |name: &str| {
                self.is_present(name)
                    || implied.contains(name)
                    || (not_none && given.iter().any(|given| given == name))
            };
            let extra: &[RowRule] = if implied.is_empty() { &[] } else { &inherited };
            let rules = rules
                .iter()
                .chain(extra)
                .filter(move |rule| declared || rule.relied.is_empty());
            close(rules, filled, given.iter().chain(fixed).cloned())
        };
        let unkeyed = self.distinct
            || (rules.iter()).any(|rule| rule.relied.is_empty() && !rule.given.is_empty());
        let whole = |closure: &Closure<'_>| {
            whole_row(closure).or_else(|| self.agreed_outputs(closure).filter(|_| self.distinct))
        };
        let leads = |closure: &Closure<'_>| {
            if let Some(needed) = whole(closure) {
                return (vec![ROW.to_owned()], closure.relied(needed));
            }
            let agreed = values.iter().filter_map(|(name, value, atom)| {
                let needed = self.agreed_group(*value, atom, closure)?;
                Some(((*name).clone(), needed))
            });
            let (agreed, needed): (Vec<_>, Vec<_>) = agreed.unzip();
            (agreed, closure.relied(needed.concat()))
        };
        let from =
            |given: &[String], not_none: bool, found: &[RowRule], implied: &HashSet<&str>| {
                let (agreed, mut relied) = leads(&lead(given, not_none, true, implied));
                // What GROUP BY, DISTINCT or a row number makes unique needs no declared key.
                if !relied.is_empty() && unkeyed {
                    let (same, _) = leads(&lead(given, not_none, false, implied));
                    if same == agreed {
                        relied.clear();
                    }
                }
                let same = found.iter().find(|rule| *rule.agreed == agreed);
                RowRule {
                    given: given.iter().map(|name| shown[name].clone()).collect(),
                    agreed: same.map_or_else(|| Arc::new(agreed), |rule| Arc::clone(&rule.agreed)),
                    not_none,
                    relied,
                }
            };
        // A shown field can tell a hidden one outright or only where it is not None.
        let mut equal: HashMap<&String, &String> = HashMap::new();
        let mut guarded = HashSet::new();
        for rule in rules {
            if let ([given], [agreed]) = (&*rule.given, &**rule.agreed)
                && shown.contains_key(given)
            {
                if !rule.not_none || self.is_present(given) {
                    equal.entry(agreed).or_insert(given);
                } else {
                    guarded.insert(agreed);
                }
            }
        }
        let mut found: Vec<RowRule> = Vec::new();
        let mut parts: IndexSet<String> = IndexSet::new();
        let mut partial = IndexSet::new();
        // Several outputs can share a long chain of conditional let bindings.
        let mut originals = HashMap::new();
        let mut path = Vec::new();
        for name in shown.keys() {
            let mut value = name;
            while let Some(inner) = self.conditionals.get(value) {
                let Entry::Vacant(entry) = originals.entry(value) else {
                    break;
                };
                entry.insert(None);
                path.push(value);
                value = inner;
            }
            if !path.is_empty() {
                let field = originals
                    .get(value)
                    .copied()
                    .unwrap_or_else(|| self.input.fields.contains_key(value).then_some(value));
                originals.extend(path.drain(..).map(|name| (name, field)));
            }
        }
        let conditional: HashSet<_> = originals.values().flatten().copied().collect();
        // Grouping sets can supply None independently of any outer JOIN.
        if self.sets.is_empty() {
            let projections = values.iter().map(|(name, _, atom)| {
                let original = originals.get(atom).copied().flatten().unwrap_or(atom);
                (*name, original, atom)
            });
            if let Some(inputs) = &self.input.optional {
                let values = projections
                    .clone()
                    .map(|(name, field, atom)| (name, field, field == atom));
                rows.optional = inputs.project(values);
            }
            // With a single grouping set each input row contributes to at
            // most one group. Tests on its projected keys still apply.
            if !self.joined
                && let Some(details) = &self.input.details
                && !self.is_total()
            {
                rows.details = Some(details.projected(self, projections));
            }
        }
        // A visible original already carries the key. Preserve the guarded equality instead
        // of multiplying the keys that a later projection or join must search.
        let mut omitted = IndexSet::new();
        if self.sets.is_empty() && (!conditional.is_empty() || !self.input.if_present.is_empty()) {
            for (name, _, atom) in &values {
                let local = originals.get(atom).copied().flatten().unwrap_or(atom);
                if !self.input.fields.contains_key(local) {
                    continue;
                }
                let original = self.input.if_present.get(local);
                if let Some(field) = original.filter(|field| !shown.contains_key(*field)) {
                    omitted.insert(field);
                }
                let first = original
                    .and_then(|field| shown.get(field))
                    .or_else(|| shown.get(local))
                    .copied()
                    .unwrap_or(shown[atom]);
                if *name != first {
                    rows.if_present.insert((*name).clone(), first.clone());
                }
            }
        }
        let mut projected = Vec::new();
        let mut joint = IndexSet::new();
        for rule in rules {
            if !omitted.is_empty() && rule.given.iter().any(|name| omitted.contains(name)) {
                let given = rule.given.iter().filter(|name| !fixed.contains(*name));
                if rule.is_key() {
                    projected.push((given.cloned().collect(), false));
                } else if self.joined {
                    joint.extend(
                        given.filter(|name| omitted.contains(*name) || shown.contains_key(*name)),
                    );
                }
            }
            let given: IndexSet<String> = (rule.given.iter())
                .filter(|name| !fixed.contains(*name))
                .map(|name| match equal.get(name) {
                    Some(other) if !shown.contains_key(name) => (*other).clone(),
                    _ => name.clone(),
                })
                .collect();
            let given: Vec<String> = given.into_iter().collect();
            let hidden: Vec<_> = (given.iter())
                .filter(|name| !shown.contains_key(*name))
                .collect();
            if !hidden.is_empty() {
                if rule.is_key() {
                    if hidden.iter().all(|name| guarded.contains(*name)) {
                        let visible = given.iter().filter(|name| shown.contains_key(*name));
                        partial.extend(visible.cloned());
                    }
                    if hidden.iter().all(|name| conditional.contains(*name)) {
                        projected.push((given, true));
                    }
                }
                continue;
            }
            let not_none = rule.not_none && !given.iter().all(|name| self.is_present(name));
            let rule = from(&given, not_none, &found, &plain);
            // A key whose input shows no other column still names a part of the row.
            parts.extend(given);
            let more = |name: &String| !rule.given.contains(name);
            if rule.agreed.iter().any(more) && !found.contains(&rule) {
                found.push(rule);
            }
        }
        if self.distinct {
            parts.extend(shown.keys().cloned());
        }
        let mut joined_key = None;
        for not_none in [false, true] {
            if (found.iter()).any(|rule| rule.is_key() && (not_none || !rule.not_none)) {
                break;
            }
            // Try these last: a non-null projection may supply the missing key fields.
            if not_none {
                parts.extend(partial.drain(..));
            }
            let given = shortest(
                parts.iter().cloned(),
                |given| lead(given, not_none, true, &plain),
                |closure| whole(closure).is_some(),
            );
            if let Some(given) = given {
                found.push(from(&given, not_none, &found, &plain));
                if self.joined && not_none {
                    joined_key = Some(given);
                }
            }
        }
        // A value that WHERE fixes, or that other shown values compute.
        let mut others = Closure {
            known: (shown.keys().chain(fixed))
                .map(|name| Cow::Borrowed(name.as_str()))
                .collect(),
            steps: Vec::new(),
        };
        for (name, value, atom) in &values {
            let first = shown.get(atom).filter(|first| *first != name);
            if let Some(first) = first {
                // One value under two names, each of which may stand in a key.
                let keys = found
                    .iter()
                    .filter(|rule| rule.is_key() && rule.given.contains(first));
                let renamed = keys.map(|rule| {
                    let mut rule = rule.clone();
                    for part in rule.given.iter_mut().filter(|part| part == first) {
                        part.clone_from(name);
                    }
                    rule
                });
                let room =
                    KEY_NAMES.saturating_sub(found.iter().filter(|rule| rule.is_key()).count());
                let renamed: Vec<RowRule> = renamed.take(room).collect();
                found.extend(renamed);
                for (one, other) in [(*first, *name), (*name, *first)] {
                    found.push(RowRule {
                        given: vec![one.clone()],
                        agreed: Arc::new(vec![other.clone()]),
                        not_none: false,
                        relied: Vec::new(),
                    });
                }
                continue;
            }
            let needed = if fixed.contains(atom) {
                Some(Vec::new())
            } else if self.field(*value).is_some() {
                None
            } else {
                others.known.remove(atom.as_str());
                let needed = self.agreed_group(*value, atom, &others);
                others.known.insert(Cow::Borrowed(atom));
                needed
            };
            let Some(needed) = needed else { continue };
            let needed: IndexSet<String> = needed.into_iter().collect();
            found.push(RowRule {
                given: (needed.iter())
                    .filter_map(|name| shown.get(name).map(|name| (*name).clone()))
                    .collect(),
                agreed: Arc::new(vec![(*name).clone()]),
                not_none: false,
                relied: Vec::new(),
            });
        }
        // A joined row needs the keys of all its inputs together. Try the omitted originals
        // after the ordinary proof, so that another key of the same input stays available.
        if !joint.is_empty()
            && let Some(key) = shortest(
                joint.into_iter().chain(&parts).cloned(),
                |given| lead(given, true, true, &plain),
                |closure| whole(closure).is_some(),
            )
            && key.iter().any(|name| omitted.contains(name))
        {
            projected.push((key, false));
        }
        // Two keys can identify the same input on different sets of rows. Knowing the
        // second key determines the first one's value, but that value may still be None.
        // Replace one input at a time and prove each candidate below with its own guards.
        let mut several = false;
        if let Some(key) = joined_key {
            let mut alternatives = IndexSet::new();
            let mut first = None;
            for rule in rules {
                let Some(row) = rule.agreed.last().filter(|name| name.ends_with('.')) else {
                    continue;
                };
                let mut given: IndexSet<_> = rule
                    .given
                    .iter()
                    .filter(|name| !fixed.contains(*name))
                    .collect();
                if !given.iter().all(|name| shown.contains_key(*name))
                    || !key.iter().any(|name| {
                        name.starts_with(row) && !self.is_present(name) && !given.contains(name)
                    })
                {
                    continue;
                }
                several |= *first.get_or_insert(row) != row;
                let mut other = IndexSet::new();
                for name in &key {
                    if name.starts_with(row) {
                        other.extend(given.drain(..));
                    } else {
                        other.insert(name);
                    }
                }
                alternatives.insert(other.into_iter().cloned().collect::<Vec<_>>());
                if alternatives.len() > KEY_NAMES {
                    break;
                }
            }
            if alternatives.len() <= KEY_NAMES {
                projected.extend(alternatives.into_iter().map(|key| (key, false)));
            }
        }
        let inherited = self
            .input
            .input_keys
            .as_deref()
            .map_or(&[][..], Vec::as_slice);
        let hidden =
            !omitted.is_empty() || conditional.iter().any(|name| !shown.contains_key(*name));
        let keep_inputs =
            self.sets.is_empty() && (!inherited.is_empty() || self.joined && (several || hidden));
        if projected.is_empty() && !keep_inputs {
            rows.rules = found;
            return;
        }
        let mut images: HashMap<_, _> = projected
            .iter()
            .flat_map(|(key, _)| key)
            .map(|name| (name, KeyImages::default()))
            .collect();
        let joined = if self.joined { rules } else { &[] };
        if keep_inputs && hidden {
            // Only collect images of the affected keys, even on a wide table.
            let masked = |name: &String| {
                omitted.contains(name) || conditional.contains(name) && !shown.contains_key(name)
            };
            for rule in joined.iter().chain(inherited) {
                if rule.agreed.last().is_some_and(|name| name.ends_with('.'))
                    && rule.given.iter().any(masked)
                {
                    for name in &rule.given {
                        images.entry(name).or_default();
                    }
                }
            }
        }
        for atom in shown.keys() {
            if images.is_empty() {
                break;
            }
            let local = originals.get(atom).copied().flatten();
            let inherited = self
                .input
                .if_present
                .get(local.unwrap_or(atom))
                .filter(|field| omitted.contains(*field));
            let original = local.filter(|field| !shown.contains_key(*field));
            for field in std::iter::once(atom).chain(original).chain(inherited) {
                let Some(names) = images.get_mut(field) else {
                    continue;
                };
                if inherited != Some(field) {
                    names.primary.push(atom);
                }
                names.all.push(atom);
            }
        }
        if keep_inputs {
            rows.input_keys = projected_inputs(joined, inherited, &shown, &images);
        }
        if projected.is_empty() {
            rows.rules = found;
            return;
        }
        // Preserve proofs using the first names of hidden fields before trying alternatives.
        let mut known: Vec<_> = found
            .iter()
            .enumerate()
            .filter_map(|(place, rule)| rule.is_key().then_some(place))
            .collect();
        for primary in [true, false] {
            for (key, hidden) in &projected {
                if primary && !hidden {
                    continue;
                }
                let room = KEY_NAMES.saturating_sub(known.len());
                if !primary && room == 0 {
                    break;
                }
                let mut candidates = projected_keys(key, &images, primary, room);
                // A proof may already cover these names in another order. Charge only new keys.
                candidates.retain(|outputs| {
                    let names: HashSet<_> = outputs.iter().map(|atom| shown[*atom]).collect();
                    !known
                        .iter()
                        .any(|&place| found[place].given.iter().all(|name| names.contains(name)))
                });
                if !primary && candidates.len() > room {
                    continue;
                }
                for outputs in candidates {
                    let given: Vec<_> = outputs.into_iter().cloned().collect();
                    let mut implied = HashSet::new();
                    for name in &given {
                        let mut value = name;
                        while let Some(inner) = self
                            .conditionals
                            .get(value)
                            .or_else(|| self.input.if_present.get(value))
                        {
                            if !implied.insert(inner.as_str()) {
                                break;
                            }
                            value = inner;
                        }
                    }
                    let rule = from(&given, true, &found, &implied);
                    if rule.is_key() {
                        known.push(found.len());
                        found.push(rule);
                    }
                }
            }
        }
        rows.rules = found;
    }

    /// The words that say how to end an order that leads no further than `closure`: with the
    /// fields of the first key that it lacks. Where `outputs` the order may name SELECT items.
    fn missing(&self, rules: &[RowRule], closure: &Closure<'_>, outputs: bool) -> String {
        let empty = || self.empty_key(rules, closure);
        let lacking = || self.lacking_key(rules, closure, outputs);
        let found = if self.distinct && outputs {
            self.lacking_outputs(rules, closure)
        } else if self.joined {
            // A JOIN gives rows without a match None in every field of the target.
            lacking().or_else(empty)
        } else {
            empty().or_else(lacking)
        };
        found
            .or_else(|| self.unselected_keys(rules, closure, outputs))
            .unwrap_or_else(|| {
                "end it with the fields of a `unique(...)` key of each source that it reads, which \
                 each table or query between them must select"
                    .to_owned()
            })
    }

    /// The test that an order which holds a whole key lacks: some of its fields may be None.
    fn empty_key(&self, rules: &[RowRule], closure: &Closure<'_>) -> Option<String> {
        // An order can determine a different key's value, including None.
        // That does not make the other key part of the order. Filtering on
        // it could discard rows even where the order already identifies them.
        let inferred: HashSet<_> = closure
            .steps
            .iter()
            .flat_map(|(_, added)| added.iter().copied())
            .collect();
        rules.iter().filter(|rule| rule.not_none).find_map(|rule| {
            // A value that is computed has the name of a `let`, or none.
            let text = |name: &String| {
                if inferred.contains(name.as_str()) {
                    return None;
                }
                let field = self.input.fields.contains_key(name).then(|| name.clone());
                Some(format!(
                    "`{} is not None`",
                    self.shown(name, false).or(field)?
                ))
            };
            let empty: Vec<String> = (rule.given.iter())
                .filter(|name| !self.is_present(name))
                .map(text)
                .collect::<Option<_>>()?;
            let filled = |name: &str| self.is_present(name) || rule.given.iter().any(|n| n == name);
            (rule.given.iter().all(|name| closure.knows(name))
                && !empty.is_empty()
                && close(rules.iter(), filled, closure.names()).knows(ROW))
            .then(|| {
                let more = empty.len().saturating_sub(LISTED);
                let mut listed = empty[..empty.len() - more].to_vec();
                if more > 0 {
                    listed.push(format!("the same test of its {more} other fields"));
                }
                format!(
                    "rows with None in a unique key tie: add {} to the query's `where`",
                    _and_list(&listed)
                )
            })
        })
    }

    /// The fields that an order lacks to lead to one row.
    fn lacking_key(
        &self,
        rules: &[RowRule],
        closure: &Closure<'_>,
        outputs: bool,
    ) -> Option<String> {
        let lead =
            |more: &[String]| self.close(rules.iter(), closure.names().chain(more.iter().cloned()));
        let total = |closure: &Closure<'_>| closure.knows(ROW);
        let mut tried: Vec<Closure<'_>> = Vec::new();
        let mut every: IndexSet<String> = IndexSet::new();
        let mut found = None;
        for rule in rules {
            // What a rule adds that starts from names which another one gave is not more.
            let given = |closure: &Closure<'_>| rule.given.iter().all(|name| closure.knows(name));
            if tried.iter().any(given)
                || !(rule.given.iter()).all(|name| self.shown(name, outputs).is_some())
            {
                continue;
            }
            let lacking: Vec<String> = (rule.given.iter())
                .filter(|name| !closure.knows(name))
                .cloned()
                .collect();
            let closure = lead(&lacking);
            if total(&closure) {
                found = Some(lacking);
                break;
            }
            tried.push(closure);
            every.extend(lacking);
        }
        let lacking = match found {
            // Each name costs a closure, and the text has a few of them.
            Some(lacking) if lacking.len() > 4 * LISTED => lacking,
            Some(lacking) => shortest(lacking, lead, total)?,
            None => shortest(every, lead, total)?,
        };
        let names = lacking.iter().filter_map(|name| self.shown(name, outputs));
        Some(format!(
            "end it with {}",
            listed(&names.collect::<Vec<_>>())
        ))
    }

    /// The group keys that an order over groups lacks, with the flags of those that some grouping set
    /// lacks. Where `outputs` it reads the outputs alone, and else a window can name them itself.
    fn unselected_keys(
        &self,
        rules: &[RowRule],
        closure: &Closure<'_>,
        outputs: bool,
    ) -> Option<String> {
        let is_flag = |name: &String| name.starts_with("grouping(");
        let select = |names: Vec<String>| {
            if !outputs {
                return format!("end it with {}", listed(&names));
            }
            if names.iter().all(is_flag) {
                let word = if names.len() == 1 { "flag" } else { "flags" };
                return format!(
                    "end it with the {word} {}, which the query must select under a name",
                    listed(&names)
                );
            }
            let word = if names.len() == 1 { "key" } else { "keys" };
            let names = listed(&names);
            format!("end it with the group {word} {names}, which the query must select")
        };
        let below = self.input.groups.iter();
        let lacking =
            below.filter(|(_, name)| name.as_ref().is_none_or(|name| !closure.knows(name)));
        let below: Vec<String> = lacking
            .map(|(text, name)| {
                let shown = name.as_ref().and_then(|name| self.shown(name, true));
                shown.unwrap_or_else(|| text.clone())
            })
            .collect();
        if !below.is_empty() {
            return Some(select(below));
        }
        if !outputs {
            return None;
        }
        let keys: IndexMap<String, Expr> = (self.group.iter().flatten())
            .map(|key| (self.atom(*key, false), *key))
            .collect();
        let lacking = shortest(
            keys.keys().cloned(),
            |more| self.close(rules.iter(), closure.names().chain(more.iter().cloned())),
            |closure| closure.knows(ROW),
        )?;
        let names: Option<Vec<String>> = (lacking.iter())
            .map(|name| {
                self.shown(name, true)
                    .or_else(|| written(self.ast, keys[name]))
            })
            .collect();
        Some(select(names.filter(|names| !names.is_empty())?))
    }

    /// The columns that the order of a DISTINCT lacks: it reads the selected ones alone.
    fn lacking_outputs(&self, rules: &[RowRule], closure: &Closure<'_>) -> Option<String> {
        let columns = self.outputs.values().map(|value| self.atom(*value, false));
        let columns: IndexSet<String> = columns.filter(|name| !closure.knows(name)).collect();
        let lacking = shortest(
            columns,
            |more| self.close(rules.iter(), closure.names().chain(more.iter().cloned())),
            |closure| self.agreed_outputs(closure).is_some(),
        )?;
        let names: Option<Vec<_>> = lacking.iter().map(|name| self.shown(name, true)).collect();
        Some(match names {
            Some(names) => format!("end it with {}", listed(&names)),
            None => "give the selected columns unambiguous names and order by them".to_owned(),
        })
    }

    /// The first SELECT item, and the first `let`, that shows each value.
    fn names(&self) -> &[HashMap<String, String>; 2] {
        self.names.get_or_init(|| {
            [&self.outputs, &self.lets].map(|values| {
                let mut names = HashMap::new();
                for (shown, value) in values.iter() {
                    if !shown.starts_with(INLINE_WINDOW_KEY) {
                        let first = names.entry(self.atom(*value, false));
                        first.or_insert_with(|| shown.clone());
                    }
                }
                names
            })
        })
    }

    /// How an order key writes the value `name`, if it can.
    fn shown(&self, name: &str, outputs: bool) -> Option<String> {
        let [selected, lets] = self.names();
        let fields = &self.input.fields;
        if fields.get(name).is_some_and(|field| !field.orderable()) {
            return None;
        }
        let output = selected.get(name).filter(|_| outputs);
        // Over groups, and of a DISTINCT, the order reads the outputs alone.
        let grouped = self.group.is_some() || !self.input.groups.is_empty();
        if outputs && (grouped || (self.distinct && output.is_none())) {
            return output.cloned();
        }
        // A bare name is first that of a field, which two inputs of a JOIN may have.
        let other = |shown: &String| {
            shown != name
                && (fields.contains_key(shown) || self.bare().contains_key(shown.as_str()))
        };
        (output.filter(|shown| !other(shown)).cloned())
            .or_else(|| self.input_text(name, outputs))
            .or_else(|| lets.get(name).cloned())
    }

    /// The field `name` of the input as the author reads it: not every column of a private
    /// relation is a field.
    fn input_text(&self, name: &str, outputs: bool) -> Option<String> {
        if !self.input.fields.contains_key(name) {
            return None;
        }
        if is_window_stage(&self.qualifier) {
            self.input.written.get(name).cloned()
        } else if outputs
            && !self.joined
            && self
                .outputs
                .get(name)
                .is_some_and(|value| self.field(*value).as_deref() != Some(name))
        {
            Some(format!("{}.{name}", self.qualifier))
        } else {
            Some(name.to_owned())
        }
    }

    fn order_text(&self, order: &[Id<OrderItem>]) -> String {
        let names: Option<Vec<String>> = (order.iter())
            .map(|item| written(self.ast, self.ast.get(*item).expression))
            .collect();
        match names {
            // A computed key of a window stands in a binding that no source names.
            Some(names)
                if (1..=LISTED).contains(&names.len())
                    && !(names.iter()).any(|name| name.starts_with(INLINE_WINDOW_KEY)) =>
            {
                format!("`order by {}`", names.join(", "))
            }
            _ => "its `order by`".to_owned(),
        }
    }

    fn limit_refusal(
        &self,
        clause: Id<LimitClause>,
        count: Option<i64>,
        rules: &[RowRule],
        closure: &Closure<'_>,
        fields: &IndexMap<String, RowFieldFact>,
    ) -> Arc<Diagnostic> {
        let (kept, rank) = match (count, self.ast.get(clause).expression) {
            (Some(1), _) => (
                "which row `limit 1` keeps".to_owned(),
                "`rank() <= 1`".to_owned(),
            ),
            (Some(n), _) => (
                format!("which {n} rows `limit {n}` keeps"),
                format!("`rank() <= {n}`"),
            ),
            (None, Expr::ParameterRefExpr(id)) => {
                let name = &self.ast.get(id).name;
                (
                    format!("which rows `limit {name}` keeps"),
                    format!("`rank() <= {name}`"),
                )
            }
            (None, _) => ("which rows `limit` keeps".to_owned(), "`rank()`".to_owned()),
        };
        let orderable = fields.values().all(RowFieldFact::orderable);
        let missing = if orderable {
            self.missing(rules, closure, true)
        } else {
            self.lacking_key(rules, closure, true)
                .unwrap_or_else(|| "end it with an orderable unique key".to_owned())
        };
        let Some(order) = self.order else {
            let all = if orderable {
                ", or name every selected column in it"
            } else {
                ""
            };
            return refusal(
                self.ast,
                clause.raw(),
                "PIE-S2389",
                &format!("No `order by` says {kept}, so two runs may keep other rows"),
                &format!("add an `order by`: {missing}{all}"),
            );
        };
        let ties = if self.distinct {
            format!("apply {rank} to the distinct rows in an outer query")
        } else {
            format!("keep the rows that tie with {rank}")
        };
        let hint = if orderable {
            format!("{missing}, {ties}, or order by every selected column")
        } else {
            format!("{missing}, or {ties}")
        };
        refusal(
            self.ast,
            order.raw(),
            "PIE-S2389",
            &format!(
                "Rows that tie on {} can change {kept}: the order ends in no unique key of its \
                 rows",
                self.order_text(&self.ast.get(order).items)
            ),
            &hint,
        )
    }

    fn window_refusal(
        &self,
        window: Id<WindowExpr>,
        rules: &[RowRule],
        closure: &Closure<'_>,
        others: bool,
    ) -> Arc<Diagnostic> {
        let name = &self.ast.get(window).identity.name;
        let (partition, order) = self.specification(window);
        let within = if partition.is_empty() {
            ""
        } else {
            " within a partition"
        };
        let missing = self.missing(rules, closure, self.group.is_some());
        let offset = [
            WindowFrameBoundKind::OffsetPreceding,
            WindowFrameBoundKind::OffsetFollowing,
        ];
        let one_key = self.frame(window).is_some_and(|(unit, bounds)| {
            unit == WindowFrameUnit::Range && bounds.iter().any(|bound| offset.contains(bound))
        });
        if order.is_empty() {
            return refusal(
                self.ast,
                window.raw(),
                "PIE-S2389",
                &format!(
                    "No `order by` says in which order `{name}` takes its rows{within}, so two \
                     runs may give other values"
                ),
                &if others {
                    format!("add an `order by`: {missing}{OTHERS}")
                } else {
                    format!(
                        "add an `order by`: {missing}, or name every column that the query reads \
                         in it"
                    )
                },
            );
        }
        let other = match name.as_str() {
            "row_number" => ", use `rank()` to give the rows that tie one number",
            "ntile" | "lag" | "lead" | "first_value" | "last_value" | "nth_value" => "",
            _ => ", use a `range` frame, which takes the rows that tie together",
        };
        refusal(
            self.ast,
            window.raw(),
            "PIE-S2389",
            &format!(
                "Rows that tie on {} can change the values of `{name}`: the order ends in no \
                 unique key of its rows{within}",
                self.order_text(&order)
            ),
            &if one_key {
                format!(
                    "a `range` frame with an offset takes one key: use a `rows` frame, and {missing}"
                )
            } else if others {
                format!("{missing}{other}{OTHERS}")
            } else {
                format!("{missing}{other}, or order by every column that the query reads")
            },
        )
    }

    /// Whether the relation's own ORDER BY gives its rows one order: its declared keys, or how to
    /// end it. `collect` reads the rows in that order.
    ///
    /// # Errors
    /// The words that say how to end the order.
    pub fn collected(&self) -> Result<Vec<SourceKey>, String> {
        let mut rules = self.row_rules();
        rules.extend(self.numbered(self.used_windows()));
        let fixed = self.fixed.iter().cloned().chain(self.qualified(&[]));
        let given = (self.order_keys().into_iter()).map(|(_, name)| name);
        let closure = self.close(rules.iter(), given.chain(fixed));
        (self
            .agreed_outputs(&closure)
            .or_else(|| whole_row(&closure)))
        .map(|needed| closure.relied(needed))
        .ok_or_else(|| {
            let missing = self.missing(&rules, &closure, true);
            format!("{missing}, or order by every column that it selects")
        })
    }
}

/// What says how the relations of a file read each other.
#[derive(Clone, Copy)]
pub struct FileFacts<'a> {
    pub type_symbols: &'a IndexMap<String, Definition>,
    pub type_expansions: &'a IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    pub source_row_schemas: &'a IndexMap<Id<SourceDef>, Arc<RowSchema>>,
    pub relation_row_schemas: &'a IndexMap<TableDefOrQueryDef, Arc<RowSchema>>,
    pub from_resolutions: &'a IndexMap<Id<FromClause>, Relation>,
    pub relation_joins: &'a IndexMap<TableDefOrQueryDef, Arc<RelationJoinsInfo>>,
    pub set_inputs: &'a SetSources,
}

impl<'a> From<&'a SemanticModel> for FileFacts<'a> {
    fn from(model: &'a SemanticModel) -> Self {
        Self {
            type_symbols: &model.type_symbols,
            type_expansions: &model.type_expansions,
            source_row_schemas: &model.source_row_schemas,
            relation_row_schemas: &model.relation_row_schemas,
            from_resolutions: &model.from_resolutions,
            relation_joins: &model.relation_joins,
            set_inputs: &model.set_inputs,
        }
    }
}

/// The input of a JOIN, its rows, and the JOIN's condition and what it requires ([`RowJoin`]).
pub struct PathRows<R> {
    pub target: R,
    pub rows: Arc<RowFacts>,
    pub equal: Vec<(String, String)>,
    pub computed: ComputedKeys,
    pub fixed: Vec<(String, bool)>,
    pub on: Option<Expr>,
}

/// The rows of the tables and queries of a file, each with the proofs of its order.
pub struct FileRows<'a> {
    ast: &'a Ast,
    facts: FileFacts<'a>,
    errors: Vec<Arc<SourceLocation>>,
    done: IndexMap<Relation, Option<Arc<RowFacts>>>,
    /// What only the fields of a relation say.
    shown: HashMap<Relation, Arc<RowFacts>>,
    found: Vec<(TableDefOrQueryDef, OrderProof)>,
}

impl<'a> FileRows<'a> {
    #[must_use]
    pub fn new(ast: &'a Ast, facts: FileFacts<'a>, reported: &[Arc<Diagnostic>]) -> Self {
        let errors = (reported.iter())
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            // Only the tests that a check block's queries add stand at no authored character.
            .filter(|diagnostic| !zero_width(&diagnostic.location))
            .map(|diagnostic| Arc::clone(&diagnostic.location));
        Self {
            ast,
            facts,
            errors: errors.collect(),
            done: IndexMap::new(),
            shown: HashMap::new(),
            found: Vec::new(),
        }
    }

    /// The proofs of each table and query that has no other error and reads none that has.
    #[must_use]
    pub fn proofs(mut self, definitions: &[Definition]) -> Vec<(TableDefOrQueryDef, OrderProof)> {
        for definition in definitions {
            // What no order-dependent site reads needs no facts.
            if let Some(root) = TableDefOrQueryDef::of(*definition)
                .filter(|definition| has_order_site(self.ast, *definition))
            {
                self.read(&relation(root));
            }
        }
        // In the order of the file, not in that of their inputs.
        let place = |item: &TableDefOrQueryDef| {
            (definitions.iter()).position(|definition| definition.raw() == item.raw())
        };
        self.found.sort_by_key(|(definition, _)| place(definition));
        self.found
    }

    /// The windows of a checked file that take rows that tie ([`OrderProof::tied`]).
    #[must_use]
    pub fn tied(ast: &Ast, model: &SemanticModel) -> Vec<Id<WindowExpr>> {
        let definitions: Vec<Definition> = (model.relation_row_schemas.keys())
            .map(|definition| match definition {
                TableDefOrQueryDef::TableDef(id) => Definition::TableDef(*id),
                TableDefOrQueryDef::QueryDef(id) => Definition::QueryDef(*id),
            })
            .collect();
        let proofs = FileRows::new(ast, model.into(), &[]).proofs(&definitions);
        (proofs.into_iter())
            .filter_map(|(_, proof)| match proof.site {
                OrderSite::Window(window) if proof.tied => Some(window),
                _ => None,
            })
            .collect()
    }

    /// What the one JOIN of `query` joins: its input, that input's rows, and the equalities and the
    /// fields held to a constant that its condition requires; `None` where an error leaves them
    /// unknown.
    /// The inputs of `definition` with their rows, and its JOINs.
    pub fn joined_rows(&mut self, definition: TableDefOrQueryDef) -> Option<JoinedRows> {
        self.select_rows(definition).map(|(rows, _)| rows)
    }

    pub(super) fn select_rows(
        &mut self,
        definition: TableDefOrQueryDef,
    ) -> Option<(JoinedRows, Arc<once::Body<Relation>>)> {
        use once::Relations as _;
        let body = self.body(&relation(definition));
        let once::Body::Select(select) = &*body else {
            return None;
        };
        let inputs = (select.inputs.iter())
            .map(|(binding, input)| Some((binding.clone(), self.read(input)?)))
            .collect::<Option<Vec<_>>>()?;
        Some(((inputs, select.joins.clone()), body))
    }

    pub(crate) fn path(&mut self, query: TableDefOrQueryDef) -> Option<PathRows<NodeId>> {
        let inputs = self.inputs(&relation(query))?;
        let rows: Vec<_> = (inputs.iter())
            .map(|input| self.read(input))
            .collect::<Option<_>>()?;
        let (_, joins) = self.joins(query, &rows)?;
        let join = joins.into_iter().next()?;
        Some(PathRows {
            target: inputs.get(join.target)?.raw(),
            rows: rows.into_iter().nth(join.target)?,
            equal: join.equal,
            computed: join.computed,
            fixed: join.fixed,
            on: join.on,
        })
    }

    /// The rows of `root`, and the proofs of the relations that it reads.
    pub(crate) fn read(&mut self, root: &Relation) -> Option<Arc<RowFacts>> {
        let mut pending = vec![(root.clone(), false)];
        while let Some((node, entered)) = pending.pop() {
            if self.done.contains_key(&node) {
                continue;
            }
            let read = self.inputs(&node);
            if !entered {
                pending.push((node, true));
                // One that is entered and still open reads itself: another error says so.
                let next: Vec<Relation> = (read.into_iter().flatten())
                    .filter(|input| !self.done.contains_key(input))
                    .filter(|input| !pending.contains(&(input.clone(), true)))
                    .collect();
                pending.extend(next.into_iter().map(|input| (input, false)));
                continue;
            }
            let inputs: Option<Vec<Arc<RowFacts>>> = read.and_then(|read| {
                (read.iter())
                    .map(|input| self.done.get(input).cloned().flatten())
                    .collect()
            });
            let rows = match (&node, derived(&node)) {
                (Relation::SourceDef(source), _) => match self.branches(*source) {
                    Some((columns, branches, distinct)) => {
                        let own = RowFacts {
                            fields: self.fields(self.facts.source_row_schemas.get(source)),
                            ..RowFacts::default()
                        };
                        let known = |branch: &Relation| self.done.get(branch).cloned().flatten();
                        inputs.map(|_| branch_rows(own, &columns, &branches, distinct, &known))
                    }
                    None => Some(self.source(*source)),
                },
                (_, definition) => (definition.zip(inputs))
                    .map(|(definition, inputs)| self.relation(definition, &inputs)),
            };
            self.done.insert(node, rows.map(Arc::new));
        }
        self.done.get(root).cloned().flatten()
    }

    /// The relations that one reads; `None` where they or its own facts are not known.
    fn inputs(&self, node: &Relation) -> Option<Vec<Relation>> {
        let Some(definition) = derived(node) else {
            let Relation::SourceDef(source) = node else {
                return None;
            };
            let Some(set) = self.facts.set_inputs.get(source) else {
                return Some(Vec::new());
            };
            let operands = set.operands.iter().map(|operand| operand.relation.clone());
            return operands.collect();
        };
        let (from, joined) = of_definition!(self.ast, definition, |node| (
            node.from_clause,
            !node.join_clauses.is_empty()
        ));
        let span = crate::py::span(self.ast, definition.raw());
        if (self.errors.iter()).any(|error| _within(self.ast, error, span.clone())) {
            return None;
        }
        if joined {
            let info = self.facts.relation_joins.get(&definition)?;
            return Some(
                info.inputs
                    .iter()
                    .map(|input| input.relation.clone())
                    .collect(),
            );
        }
        Some(vec![self.facts.from_resolutions.get(&from)?.clone()])
    }

    /// The columns of a set operation, the operands that its rows come from, each with its columns,
    /// and whether it holds no row twice.
    fn branches(&self, source: Id<SourceDef>) -> Option<Branches> {
        let set = self.facts.set_inputs.get(&source)?;
        let used = match set.kind {
            SetOperationKind::Union | SetOperationKind::RecursiveUnion => set.operands.len(),
            SetOperationKind::Except | SetOperationKind::Intersect => 1,
        };
        let names = |rows: Option<&Arc<RowSchema>>| -> Vec<String> {
            (rows
                .into_iter()
                .flat_map(|rows| rows.fields.keys().cloned()))
            .collect()
        };
        let branches = (set.operands.iter().take(used)).filter_map(|operand| {
            let relation = operand.relation.clone()?;
            let rows = match (&relation, derived(&relation)) {
                (Relation::SourceDef(id), _) => self.facts.source_row_schemas.get(id),
                (_, definition) => {
                    definition.and_then(|item| self.facts.relation_row_schemas.get(&item))
                }
            };
            Some((relation, names(rows)))
        });
        Some((
            names(self.facts.source_row_schemas.get(&source)),
            branches.collect(),
            set.quantifier == SetOperationQuantifier::Distinct,
        ))
    }

    pub(crate) fn shape(&self, source: Id<SourceDef>) -> Option<Id<ShapeDef>> {
        (self.ast.get(source).shape_name.as_ref())
            .and_then(|name| self.facts.type_symbols.get(name))
            .and_then(|item| match item {
                Definition::ShapeDef(shape) => Some(*shape),
                _ => None,
            })
    }

    fn source(&self, source: Id<SourceDef>) -> RowFacts {
        let shape = self.shape(source);
        let fields = self.fields(self.facts.source_row_schemas.get(&source));
        let mut rows = source_rows(self.ast, source, shape, fields);
        let mut written = self.written(source).into_iter();
        let count = written.next().and_then(|rows| i64::try_from(rows).ok());
        let keys = written
            .filter_map(|place| rows.fields.get_index(place))
            .map(|(name, _)| RowRule::key(vec![name.clone()], false, Vec::new()));
        rows.rules.extend(keys.collect::<Vec<_>>());
        rows.at_most(count)
    }

    /// The number of rows of a VALUES body and the places of its keys, which its lowered connector
    /// carries.
    fn written(&self, source: Id<SourceDef>) -> Vec<usize> {
        let Expr::CallExpr(call) = self.ast.get(source).connector else {
            return Vec::new();
        };
        if _callee_name(self.ast, call) != FILE_VALUES {
            return Vec::new();
        }
        (self.ast.get(call).arguments.iter())
            .filter_map(|argument| match argument {
                Expr::LiteralExpr(id) => match &self.ast.get(*id).value {
                    LiteralValue::Int(value) => value.decimal_unlimited().parse().ok(),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// The JOINs of a relation, and the bindings of `inputs`; `None` where it has no JOIN.
    fn joins(&self, definition: TableDefOrQueryDef, inputs: &[Arc<RowFacts>]) -> Option<Joined> {
        let info = (self.facts.relation_joins.get(&definition)).filter(|_| {
            of_definition!(self.ast, definition, |node| !node.join_clauses.is_empty())
        })?;
        let inputs: Vec<_> = (info.inputs.iter().zip(inputs))
            .map(|(input, rows)| (input.binding.clone(), Arc::clone(rows)))
            .collect();
        let joins = file_joins(self.ast, info, &inputs);
        Some((inputs, joins))
    }

    fn relation(&mut self, definition: TableDefOrQueryDef, inputs: &[Arc<RowFacts>]) -> RowFacts {
        let joined = self
            .joins(definition, inputs)
            .map(|(inputs, joins)| joined_rows(&inputs, &joins));
        let empty = RowFacts::default();
        let input = joined.as_ref().or(inputs.first().map(|rows| &**rows));
        let (captured, reads, calls) = (HashMap::new(), HashMap::new(), HashMap::new());
        let relation = OrderedRelation::new(
            self.ast,
            definition,
            input.unwrap_or(&empty),
            &captured,
            &reads,
            &calls,
        );
        let fields = self.fields(self.facts.relation_row_schemas.get(&definition));
        let (proofs, rows) = relation.proofs(fields);
        (self.found).extend(proofs.into_iter().map(|proof| (definition, proof)));
        rows
    }

    fn fields(&self, schema: Option<&Arc<RowSchema>>) -> IndexMap<String, RowFieldFact> {
        (schema.into_iter())
            .flat_map(|schema| &schema.fields)
            .map(|(name, field)| {
                let mut resolved = Some(&field.resolved_type);
                if field.resolved_type.kind == TypeKind::TypeAlias {
                    resolved = (field.resolved_type.definition)
                        .and_then(|raw| self.ast.cast::<TypeDef>(raw))
                        .and_then(|alias| {
                            self.facts.type_expansions.get(&self.ast.get(alias).base)
                        });
                }
                let known = resolved.filter(|found| found.kind != TypeKind::Unknown);
                let fact = RowFieldFact {
                    may_be_none: field.nullability != EffectiveNullability::NonNull,
                    type_name: known.map(|found| found.name.clone()),
                    digits: field.digits,
                };
                (name.clone(), fact)
            })
            .collect()
    }
}

/// The columns of a set, the relations that its rows come from with their columns, and whether it
/// holds no row twice.
type Branches = (Vec<String>, Vec<(Relation, Vec<String>)>, bool);

/// The inputs of a relation by their bindings, and its JOINs.
type Joined = (Vec<(String, Arc<RowFacts>)>, Vec<RowJoin>);

impl once::Relations for FileRows<'_> {
    type Id = Relation;

    fn body(&mut self, relation: &Relation) -> Arc<once::Body<Relation>> {
        let Some(definition) = derived(relation) else {
            // Each visit of a walk is a row of its own, whatever rows its steps join.
            let set = match relation {
                Relation::SourceDef(source) => self.branches(*source),
                _ => None,
            };
            let set = set.filter(|(_, branches, _)| {
                let mut branches = branches
                    .iter()
                    .map(|(branch, _)| <Self as repeated::Described>::node(branch));
                !branches.all(|branch| crate::py::span(self.ast, branch).occurrence != 0)
            });
            return Arc::new(
                set.map_or(once::Body::Own, |(columns, branches, distinct)| {
                    once::Body::Branches {
                        columns,
                        branches,
                        distinct,
                    }
                }),
            );
        };
        let Some(read) = self.inputs(relation) else {
            return Arc::new(once::Body::Unknown);
        };
        let (mut bindings, mut joins) = (vec![String::new()], Vec::new());
        if of_definition!(self.ast, definition, |node| !node.join_clauses.is_empty()) {
            let rows: Option<Vec<_>> = (read.iter())
                .map(|input| once::Relations::fields(self, input))
                .collect();
            let Some((inputs, joined)) = rows.and_then(|rows| self.joins(definition, &rows)) else {
                return Arc::new(once::Body::Unknown);
            };
            bindings = inputs.into_iter().map(|(name, _)| name).collect();
            joins = joined;
        }
        Arc::new(once::Body::Select(once::Select {
            definition,
            inputs: bindings.into_iter().zip(read).collect(),
            joins,
            captured: HashMap::new(),
            reads: HashMap::new(),
            // The analysis writes the body of each call in its place.
            calls: HashMap::new(),
            set: None,
            named: Named::new(self.ast, definition),
        }))
    }

    fn fields(&mut self, relation: &Relation) -> Option<Arc<RowFacts>> {
        let Some(definition) = derived(relation) else {
            return self.read(relation);
        };
        if let Some(known) = self.shown.get(relation) {
            return Some(Arc::clone(known));
        }
        let schema = self.facts.relation_row_schemas.get(&definition)?;
        let rows = Arc::new(RowFacts {
            fields: FileRows::fields(self, Some(schema)),
            ..RowFacts::default()
        });
        (self.shown).insert(relation.clone(), Arc::clone(&rows));
        Some(rows)
    }

    fn has_field(&mut self, relation: &Relation, name: &str) -> bool {
        match derived(relation) {
            Some(definition) => (self.facts.relation_row_schemas.get(&definition))
                .is_some_and(|schema| schema.fields.contains_key(name)),
            None => (self.read(relation))
                .is_some_and(|rows| rows.open || rows.fields.contains_key(name)),
        }
    }

    fn rows(&mut self, _: &Ast, relation: &Relation) -> Option<Arc<RowFacts>> {
        self.read(relation)
    }
}

impl repeated::Described for FileRows<'_> {
    fn node(relation: &Relation) -> NodeId {
        match relation {
            Relation::SourceDef(id) => id.raw(),
            Relation::TableDef(id) => id.raw(),
            Relation::QueryDef(id) => id.raw(),
        }
    }

    fn is_let(&self, relation: &Relation) -> bool {
        // A file gives each of its private relations such a name, that of VALUES among them.
        let name = self.ast.node(Self::node(relation)).text_field("name");
        name.is_some_and(|name| {
            name.starts_with('$') && !name.contains("$values$") && !is_hidden_query(name)
        })
    }
}

/// The rows of a set body: a key of one branch is one of the whole where each other branch has
/// None in it, and the rows of an `except` or `intersect` are rows of its first operand.
#[must_use]
pub fn branch_rows<R>(
    mut own: RowFacts,
    columns: &[String],
    branches: &[(R, Vec<String>)],
    distinct: bool,
    known: &dyn Fn(&R) -> Option<Arc<RowFacts>>,
) -> RowFacts {
    let branches: Vec<_> = (branches.iter())
        .map(|(branch, names)| (known(branch), names))
        .collect();
    own.sqlite = (branches.iter()).any(|(rows, _)| rows.as_ref().is_some_and(|rows| rows.sqlite));
    let empty = |branch: &(Option<Arc<RowFacts>>, &Vec<String>), place: usize| {
        let (rows, names) = branch;
        (rows.as_ref().zip(names.get(place))).is_some_and(|(rows, name)| rows.nulls.contains(name))
    };
    let mut projected = Vec::new();
    for (place, (rows, names)) in branches.iter().enumerate() {
        let Some(rows) = rows else { continue };
        let mut positions = HashMap::new();
        let mut images: HashMap<_, KeyImages<'_>> = HashMap::new();
        for (place, name) in names.iter().enumerate() {
            positions
                .entry(name)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(place));
            if !rows.if_present.is_empty() {
                images.entry(name).or_default().all.push(name);
            }
        }
        // A conditional field can separate branches even where its original does not.
        // Test the actual output positions, including every other part of the key.
        for (name, field) in &rows.if_present {
            if let Some(image) = images.get_mut(field) {
                image.all.push(name);
            }
        }
        let key = |fields: Vec<&String>, not_none: bool, rule: &RowRule| {
            let given = fields
                .into_iter()
                .map(|name| positions.get(name).copied().flatten())
                .collect::<Option<Vec<_>>>()?;
            let apart = (branches.iter().enumerate())
                .filter(|(other, _)| *other != place)
                .all(|(_, other)| given.iter().any(|column| empty(other, *column)));
            if !apart {
                return None;
            }
            let given = given
                .into_iter()
                .map(|column| columns.get(column).cloned())
                .collect::<Option<Vec<_>>>()?;
            Some(RowRule::key(
                given,
                not_none || branches.len() > 1,
                rule.relied.clone(),
            ))
        };
        for rule in rows.rules.iter().filter(|rule| rule.is_key()) {
            if let Some(direct) = key(rule.given.iter().collect(), rule.not_none, rule) {
                own.rules.push(direct);
            }
            if projected.len() > KEY_NAMES
                || images.is_empty()
                || !rule
                    .given
                    .iter()
                    .any(|name| images.get(name).is_some_and(|image| image.all.len() > 1))
            {
                continue;
            }
            // The first combination is the direct key just tried.
            for fields in projected_keys(&rule.given, &images, false, KEY_NAMES)
                .into_iter()
                .skip(1)
            {
                if let Some(key) = key(fields, true, rule)
                    && !projected.contains(&key)
                {
                    projected.push(key);
                    if projected.len() > KEY_NAMES {
                        break;
                    }
                }
            }
        }
    }
    if distinct {
        // Each row of a walk has None for the source of its edge.
        let key = columns.iter().filter(|name| !name.starts_with(EDGE_KEY));
        own.rules
            .push(RowRule::key(key.cloned().collect(), false, Vec::new()));
    }
    if !projected.is_empty() && projected.len() <= KEY_NAMES {
        projected.retain(|key| !own.rules.contains(key));
        let room = KEY_NAMES.saturating_sub(own.rules.iter().filter(|rule| rule.is_key()).count());
        if projected.len() <= room {
            own.rules.extend(projected);
        }
    }
    own.nulls = (columns.iter().enumerate())
        .filter(|(place, _)| branches.iter().all(|branch| empty(branch, *place)))
        .map(|(_, column)| column.clone())
        .collect();
    own
}

fn derived(relation: &Relation) -> Option<TableDefOrQueryDef> {
    match relation {
        Relation::SourceDef(_) => None,
        Relation::TableDef(id) => Some(TableDefOrQueryDef::TableDef(*id)),
        Relation::QueryDef(id) => Some(TableDefOrQueryDef::QueryDef(*id)),
    }
}

pub(crate) fn relation(definition: TableDefOrQueryDef) -> Relation {
    match definition {
        TableDefOrQueryDef::TableDef(id) => Relation::TableDef(id),
        TableDefOrQueryDef::QueryDef(id) => Relation::QueryDef(id),
    }
}

#[derive(Default)]
struct KeyImages<'a> {
    /// The direct field if shown, otherwise the first name of each conditional expression.
    primary: Vec<&'a String>,
    all: Vec<&'a String>,
}

/// One primary projection per field never multiplies keys. For alternatives, bound the
/// complete product before discounting the names that already have a proof.
fn projected_keys<'a>(
    key: &[String],
    images: &HashMap<&String, KeyImages<'a>>,
    primary: bool,
    room: usize,
) -> Vec<Vec<&'a String>> {
    let limit = if primary { room.max(1) } else { KEY_NAMES };
    let mut count = 1usize;
    let mut choices = Vec::with_capacity(key.len());
    for field in key {
        let Some(images) = images.get(field) else {
            return Vec::new();
        };
        let names = if primary {
            &images.primary
        } else {
            &images.all
        };
        count = count.saturating_mul(names.len());
        if count == 0 || count > limit {
            return Vec::new();
        }
        choices.push(names.as_slice());
    }
    let mut keys = vec![Vec::with_capacity(key.len())];
    for names in choices {
        if let [one] = names {
            for key in &mut keys {
                key.push(*one);
            }
        } else {
            keys = keys
                .into_iter()
                .flat_map(|prefix| {
                    names.iter().map(move |name| {
                        let mut key = prefix.clone();
                        key.push(*name);
                        key
                    })
                })
                .collect();
        }
    }
    keys
}

/// The names of `names` that make `holds` true of what they lead to, without those that the others
/// give.
fn shortest<'a>(
    names: impl IntoIterator<Item = String>,
    lead: impl Fn(&[String]) -> Closure<'a>,
    holds: impl Fn(&Closure<'a>) -> bool,
) -> Option<Vec<String>> {
    let mut chosen: Vec<String> = Vec::new();
    let mut closure = lead(&chosen);
    for name in names {
        if holds(&closure) {
            break;
        }
        if !closure.knows(&name) {
            chosen.push(name);
            closure = lead(&chosen);
        }
    }
    if !holds(&closure) {
        return None;
    }
    for position in (0..chosen.len()).rev() {
        let mut rest = chosen.clone();
        rest.remove(position);
        if holds(&lead(&rest)) {
            chosen = rest;
        }
    }
    Some(chosen)
}

/// The first of `names` as an order writes them, and how many follow.
fn listed(names: &[String]) -> String {
    let more = names.len().saturating_sub(LISTED);
    let first = names[..names.len() - more].join(", ");
    if more == 0 {
        format!("`{first}`")
    } else {
        format!("`{first}` and {more} more fields")
    }
}

/// The text of a field or name.
fn written(ast: &Ast, expression: Expr) -> Option<String> {
    match as_written(ast, expression) {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => Some(ast.get(id).parts.join(".")),
        _ => None,
    }
}

/// The proof that rows which agree are one row.
fn whole_row(closure: &Closure<'_>) -> Option<Vec<String>> {
    closure.knows(ROW).then(|| vec![ROW.to_owned()])
}

/// The name of a flag of `keys` among the values that rows agree on.
fn flag_atom(keys: &[String]) -> String {
    format!("grouping({})", keys.join(", "))
}

fn name_expression(name: NameOrDotted) -> Expr {
    match name {
        NameOrDotted::NameExpr(id) => Expr::NameExpr(id),
        NameOrDotted::DottedNameExpr(id) => Expr::DottedNameExpr(id),
    }
}

fn refusal(ast: &Ast, node: NodeId, code: &str, message: &str, hint: &str) -> Arc<Diagnostic> {
    Arc::new(crate::py::diagnostic(
        crate::py::span(ast, node),
        code,
        Severity::Error,
        format!("{message}; {hint}"),
        Some(hint.to_owned()),
    ))
}
