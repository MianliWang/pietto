//! `pietto describe`: the models of a file or project as the document `pietto.catalog.v1`, or as
//! text. The catalog shows what the check found; it resolves no name and proves nothing itself.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, ModelItem, ModelMemberDef, ModelPathDef, NodeId, SourceDef,
};
use pietto_cli_text::cli_json::{_location_to_json_dict, json_object, json_opt_str, json_str};
use pietto_diag::errors::SourceLocation;
use pietto_semantic::semantic::aggregates::{semantic_aggregate_call_name, value_over_no_rows};
use pietto_semantic::semantic::expressions::TypeExpansions;
use pietto_semantic::semantic::model::EffectiveNullability;
use pietto_semantic::semantic::models::{MemberFact, ModelFact, PathFact};
use pietto_semantic::semantic::total_order::{RowFacts, RowRule, path_proofs};
use pietto_semantic::semantic::typed_places::TypedPlaces;
use pietto_syntax::source_format::canonical_source;
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::_editor_facts::{_kind, _span_location, EditorFacts};
use crate::_editor_names::{Text, canonical_text, shown_type};

pub const FORMAT: &str = "pietto.catalog.v1";

/// A relation by its declaration; a file has no `module`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogRelation {
    pub module: Option<PyStr>,
    /// `source`, `table` or `query`.
    pub kind: String,
    pub name: String,
}

/// Fields that no two rows of a relation share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogKey {
    /// `None` for a key that the check derived.
    pub name: Option<String>,
    pub fields: Vec<String>,
    /// Whether none of the fields may be None.
    pub strict: bool,
}

/// A type, no alias of one, empty where the check knows none, and what it knows of None.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogValue {
    pub type_text: String,
    pub nullability: EffectiveNullability,
}

/// A member that a measure reads, by its model, and the paths that lead there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogReference {
    pub module: Option<PyStr>,
    pub model: String,
    pub name: String,
    pub path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogMemberKind {
    Path {
        target: CatalogRelation,
        /// The key of `target` that the condition fills: the path reaches one row at most.
        proof: Option<CatalogKey>,
        /// The key of the model's relation that it fills: a row of `target` has one row at most.
        reverse_proof: Option<CatalogKey>,
    },
    Dimension {
        value: CatalogValue,
        expression: String,
    },
    Measure {
        value: CatalogValue,
        expression: String,
        /// The relation whose rows it counts once each, and the first strict key of that relation;
        /// `None` where its parts have several.
        grain: Option<(CatalogRelation, Option<CatalogKey>)>,
        /// The function of a measure that is one aggregate call.
        aggregate: Option<String>,
        /// The value of that call over no rows, `None` for None.
        empty: Option<&'static str>,
        references: Vec<CatalogReference>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogMember {
    pub name: String,
    /// The place of the name, as of a model.
    pub location: Arc<SourceLocation>,
    pub kind: CatalogMemberKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogModel {
    pub module: Option<PyStr>,
    pub name: String,
    pub exported: bool,
    pub location: Arc<SourceLocation>,
    pub relation: CatalogRelation,
    pub keys: Vec<CatalogKey>,
    /// `None` for a source without a shape, whose fields nobody declares.
    pub fields: Option<Vec<(String, CatalogValue)>>,
    pub members: Vec<CatalogMember>,
}

/// The keys of a relation with these `rows`: each that the shape of `source` declares, in its order,
/// or, of a table or query, each derived one that holds no other.
#[must_use]
pub fn catalog_keys(ast: &Ast, rows: &RowFacts, source: Option<Id<SourceDef>>) -> Vec<CatalogKey> {
    let mut keys: Vec<CatalogKey> = Vec::new();
    for rule in rows.rules.iter().filter(|rule| rule.is_key()) {
        let fields: Option<Vec<_>> = (rule.given.iter())
            .map(|name| rows.fields.get(name))
            .collect();
        // A key among the rows of one outer row only.
        let Some(fields) = fields else { continue };
        keys.push(CatalogKey {
            name: match rule.relied.as_slice() {
                [(of, key)] if source == Some(*of) => Some(ast.get(*key).name.clone()),
                _ => None,
            },
            fields: rule.given.clone(),
            strict: fields.iter().all(|field| !field.may_be_none),
        });
    }
    if source.is_some() {
        return keys;
    }
    let holds_other = |place: usize, key: &CatalogKey| {
        (keys.iter().enumerate()).any(|(at, other)| {
            other.fields.iter().all(|field| key.fields.contains(field))
                && (other.fields.len() < key.fields.len() || at < place)
        })
    };
    (keys.iter().enumerate())
        .filter(|(place, key)| !holds_other(*place, key))
        .map(|(_, key)| key.clone())
        .collect()
}

/// What the check of a file or project found, for its [`catalog`].
pub struct CatalogInput<'a> {
    pub ast: &'a Ast,
    pub models: &'a [ModelFact],
    pub types: &'a TypedPlaces,
    /// The types that the aliases of a file stand for; the check of a project types by them.
    pub aliases: Option<&'a TypeExpansions>,
    /// The facts and the text of each module; a file is the one module `None`.
    pub modules: HashMap<Option<PyStr>, (Arc<EditorFacts>, &'a str)>,
    /// The path of a file.
    pub path: Option<&'a PyStr>,
}

/// The catalog of each model, in their order.
#[must_use]
pub fn catalog(input: &CatalogInput<'_>) -> Vec<CatalogModel> {
    let members = (input.models.iter())
        .flat_map(|model| model.members.iter().map(move |member| (model, member)));
    let builder = Builder {
        input,
        expressions: expressions(input),
        members: members.map(|found| (found.1.item, found)).collect(),
        paths: (input.models.iter())
            .flat_map(|model| &model.paths)
            .map(|path| (path.item, path))
            .collect(),
    };
    (input.models.iter())
        .map(|model| builder.model(model))
        .collect()
}

/// A declaration and its module, as [`ModelFact`] names it.
type Declared = (Option<PyStr>, NodeId);

struct Builder<'a> {
    input: &'a CatalogInput<'a>,
    expressions: HashMap<Id<ModelMemberDef>, String>,
    members: HashMap<Id<ModelMemberDef>, (&'a ModelFact, &'a MemberFact)>,
    paths: HashMap<Id<ModelPathDef>, &'a PathFact>,
}

impl<'a> Builder<'a> {
    /// The relation whose rows the measure `member` of `model` aggregates, None where its
    /// aggregates stand behind several chains of paths.
    fn grain(
        &self,
        model: &'a ModelFact,
        member: &'a MemberFact,
    ) -> Option<(&'a Declared, &'a RowFacts)> {
        let mut found: Option<Vec<Id<ModelPathDef>>> = None;
        let mut pending = vec![(member, Vec::new())];
        let mut seen = HashSet::from([(member.item, Vec::new())]);
        while let Some((member, chain)) = pending.pop() {
            if !member.aggregates.is_empty() {
                match &found {
                    None => found = Some(chain.clone()),
                    Some(known) if *known == chain => {}
                    Some(_) => return None,
                }
            }
            for read in member.reads.iter().filter(|read| !read.inside) {
                let Some((_, next)) = self.members.get(&read.member) else {
                    continue;
                };
                let chain = [&chain[..], &read.paths[..]].concat();
                if next.measure && seen.insert((next.item, chain.clone())) {
                    pending.push((next, chain));
                }
            }
        }
        match found?.last() {
            Some(path) => (self.paths.get(path)).map(|path| (&path.target, &*path.rows)),
            None => Some((&model.relation, &*model.rows)),
        }
    }

    fn relation(&self, relation: &Declared) -> CatalogRelation {
        let node = self.input.ast.node(relation.1);
        CatalogRelation {
            module: relation.0.clone(),
            kind: _kind(self.input.ast, relation.1),
            name: node.text_field("name").unwrap_or_default().to_owned(),
        }
    }

    fn keys(&self, relation: &Declared, rows: &RowFacts) -> Vec<CatalogKey> {
        let source = match Definition::of(self.input.ast, relation.1) {
            Some(Definition::SourceDef(source)) => Some(source),
            _ => None,
        };
        catalog_keys(self.input.ast, rows, source)
    }

    fn fields(&self, model: &ModelFact) -> Option<Vec<(String, CatalogValue)>> {
        let name = &self.input.ast.get(model.node).name;
        let (facts, _) = self.input.modules.get(&model.module)?;
        let mut relations = (facts.scope.names.iter()).filter(|found| found.name == *name);
        let relation = relations.find_map(|found| found.relation.as_ref())?;
        let fields = (relation.columns.iter()).map(|column| {
            let value = CatalogValue {
                type_text: (column.stands_for.as_ref())
                    .unwrap_or(&column.type_text)
                    .clone(),
                nullability: column.nullability,
            };
            (column.name.clone(), value)
        });
        // A source without a shape.
        Some(fields.collect()).filter(|fields: &Vec<_>| !fields.is_empty())
    }

    fn model(&self, model: &'a ModelFact) -> CatalogModel {
        let ast = self.input.ast;
        let node = ast.get(model.node);
        let keys = self.keys(&model.relation, &model.rows);
        let members = (node.items.iter())
            .filter_map(|item| {
                let (name, at, kind) = match item {
                    ModelItem::ModelPathDef(id) => {
                        let (item, path) = (ast.get(*id), self.paths.get(id)?);
                        (&item.name, &item.name_span, self.path(model, path, &keys))
                    }
                    ModelItem::ModelMemberDef(id) => {
                        let (item, (_, member)) = (ast.get(*id), self.members.get(id)?);
                        (&item.name, &item.name_span, self.member(model, member))
                    }
                };
                Some(CatalogMember {
                    name: name.clone(),
                    location: _span_location(at, self.input.path),
                    kind,
                })
            })
            .collect();
        CatalogModel {
            module: model.module.clone(),
            name: node.name.clone(),
            exported: model.exported,
            location: _span_location(&node.name_span, self.input.path),
            relation: self.relation(&model.relation),
            keys,
            fields: self.fields(model),
            members,
        }
    }

    fn path(&self, model: &ModelFact, path: &PathFact, keys: &[CatalogKey]) -> CatalogMemberKind {
        let ast = self.input.ast;
        let from = (ast.get(model.node).name.as_str(), &model.rows);
        let to = (ast.get(path.item).name.as_str(), &path.rows);
        let own = self.keys(&path.target, &path.rows);
        CatalogMemberKind::Path {
            target: self.relation(&path.target),
            proof: proving_key(from, to, path, &own),
            reverse_proof: proving_key(to, from, path, keys),
        }
    }

    fn member(&self, model: &'a ModelFact, fact: &'a MemberFact) -> CatalogMemberKind {
        let ast = self.input.ast;
        let member = ast.get(fact.item);
        let expression = self.expressions.get(&fact.item).cloned();
        let expression = expression.unwrap_or_default();
        let span = ast.node(fact.written.raw()).span();
        let value = match span.and_then(|span| self.input.types.get(span)) {
            Some(found) => CatalogValue {
                type_text: canonical_text(ast, found, self.input.aliases),
                nullability: found.nullability,
            },
            None => CatalogValue {
                type_text: String::new(),
                nullability: EffectiveNullability::Unknown,
            },
        };
        if !fact.measure {
            return CatalogMemberKind::Dimension { value, expression };
        }
        let whole = fact.aggregates == [member.expression];
        let aggregate = whole.then(|| match member.expression {
            Expr::AnyExpr(_) => Some("any".to_owned()),
            call => semantic_aggregate_call_name(ast, call),
        });
        let aggregate = aggregate.flatten();
        let empty = aggregate.as_deref().and_then(value_over_no_rows);
        // The check cannot say so in a file whose source has no shape.
        let nullability = empty.map_or(value.nullability, |_| EffectiveNullability::NonNull);
        let value = CatalogValue {
            nullability,
            ..value
        };
        let mut seen = HashSet::new();
        let references = (fact.reads.iter())
            .filter(|read| seen.insert((read.member, &read.paths)))
            .filter_map(|read| {
                let (of, _) = self.members.get(&read.member)?;
                Some(CatalogReference {
                    module: of.module.clone(),
                    model: ast.get(of.node).name.clone(),
                    name: ast.get(read.member).name.clone(),
                    path: (read.paths.iter())
                        .map(|path| ast.get(*path).name.clone())
                        .collect(),
                })
            })
            .collect();
        CatalogMemberKind::Measure {
            value,
            expression,
            grain: self.grain(model, fact).map(|(relation, rows)| {
                let keys = self.keys(relation, rows);
                let key = keys.into_iter().find(|key| key.strict);
                (self.relation(relation), key)
            }),
            empty,
            aggregate,
            references,
        }
    }
}

/// The first of `keys`, those of `to`, that the condition of `path` fills, so that a row of `from`
/// reaches one row of `to` at most. [`PathProofs`](pietto_semantic::semantic::total_order::PathProofs)
/// names the declared keys that a proof rests on instead: none for a GROUP BY key.
fn proving_key(
    from: (&str, &Arc<RowFacts>),
    to: (&str, &Arc<RowFacts>),
    path: &PathFact,
    keys: &[CatalogKey],
) -> Option<CatalogKey> {
    let proven = |own: &Arc<RowFacts>, other: &Arc<RowFacts>| {
        let (from, to) = ((from.0, own), (to.0, other));
        (path_proofs(from, to, &path.equal, &path.computed, &path.fixed).one).is_some()
    };
    if !proven(from.1, to.1) {
        return None;
    }
    // The fields of `to` that the condition fills.
    let filled = (path.equal.iter().chain(&path.computed.shifted))
        .flat_map(|(left, right)| [left, right])
        .chain(path.computed.filled.iter().map(|(field, _)| field))
        .chain(path.fixed.iter().map(|(field, _)| field));
    let mut fields: Vec<String> = Vec::new();
    for field in filled.filter_map(|name| name.strip_prefix(to.0)?.strip_prefix('.')) {
        if !fields.iter().any(|known| known == field) {
            fields.push(field.to_owned());
        }
    }
    // It says nothing of another field, unless it fills a conditional copy of it.
    let named =
        |field: &String| fields.contains(field) || to.1.if_present.values().any(|of| of == field);
    // Each key alone. A proof starts from the whole row of `from`, so that its rules add nothing.
    let (mut own, mut other) = (Arc::clone(from.1), Arc::clone(to.1));
    Arc::make_mut(&mut own).rules.clear();
    for key in keys.iter().filter(|key| key.fields.iter().all(named)) {
        let rule = RowRule::key(key.fields.clone(), !key.strict, Vec::new());
        Arc::make_mut(&mut other).rules = vec![rule];
        if proven(&own, &other) {
            return Some(key.clone());
        }
    }
    // Several rules prove it together: these fields are a key.
    Some(CatalogKey {
        name: None,
        fields,
        strict: false,
    })
}

/// The models that `module` and `name` select, each exactly where it is given.
#[must_use]
pub fn selected(
    mut models: Vec<CatalogModel>,
    module: Option<&PyStr>,
    name: Option<&PyStr>,
) -> Vec<CatalogModel> {
    models.retain(|model| {
        module.is_none_or(|module| model.module.as_ref() == Some(module))
            && name.is_none_or(|name| name == model.name.as_str())
    });
    models
}

/// The definition of each member as the author wrote it, whatever the check read in its place.
fn expressions(input: &CatalogInput<'_>) -> HashMap<Id<ModelMemberDef>, String> {
    let mut expressions = HashMap::new();
    for (module, (_, text)) in &input.modules {
        let text = Text::new(text);
        let members = (input.models.iter())
            .filter(|model| model.module == *module)
            .flat_map(|model| &model.members);
        let (items, written): (Vec<_>, Vec<_>) = members
            .map(|member| {
                let member_def = input.ast.get(member.item);
                let name = &member_def.name_span;
                let written = text.after((name.end_line, name.end_column), &member_def.span);
                let written = written.strip_prefix('=').unwrap_or(written);
                (member.item, written.trim_start())
            })
            .unzip();
        expressions.extend(items.into_iter().zip(expression_texts(&written)));
    }
    expressions
}

/// Each of `written`, the text of one expression, as `pietto fmt` writes it on one line, without
/// comments; as it is where it is none. One parse reads all of them, unless one is no expression.
#[must_use]
pub fn expression_texts(written: &[&str]) -> Vec<String> {
    if written.is_empty() {
        return Vec::new();
    }
    let (before, item) = ("query q:\n    from r\n    select:\n", "        x = ");
    let items: String = (written.iter())
        .map(|text| format!("{item}{text}\n"))
        .collect();
    let read = || {
        let text = canonical_source(&format!("{before}{items}")).ok()?;
        let lines = text.strip_prefix(before)?.lines();
        let texts: Option<Vec<_>> = lines
            .map(|line| Some(line.strip_prefix(item)?.to_owned()))
            .collect();
        texts.filter(|texts| texts.len() == written.len())
    };
    match (read(), written) {
        (Some(texts), _) => texts,
        (None, [one]) => vec![(*one).to_owned()],
        (None, _) => (written.iter())
            .flat_map(|one| expression_texts(&[one]))
            .collect(),
    }
}

/// The document: `status` is `error` where `models` is empty for that reason.
#[must_use]
pub fn catalog_document(
    ok: bool,
    models: &[CatalogModel],
    diagnostics: Vec<Value>,
    cli_errors: Vec<Value>,
) -> Value {
    json_object([
        ("format", json_str(FORMAT)),
        ("status", json_str(if ok { "ok" } else { "error" })),
        ("models", Value::Array(models.iter().map(model).collect())),
        ("diagnostics", Value::Array(diagnostics)),
        ("cli_errors", Value::Array(cli_errors)),
    ])
}

fn texts(items: &[String]) -> Value {
    Value::Array(items.iter().map(json_str).collect())
}

fn relation(relation: &CatalogRelation) -> Value {
    json_object([
        ("module", json_opt_str(relation.module.as_ref())),
        ("kind", json_str(&relation.kind)),
        ("name", json_str(&relation.name)),
    ])
}

fn key(key: Option<&CatalogKey>) -> Value {
    key.map_or(Value::Null, |key| {
        json_object([
            ("name", json_opt_str(key.name.as_ref())),
            ("fields", texts(&key.fields)),
        ])
    })
}

fn type_text(value: &CatalogValue) -> Value {
    json_opt_str(Some(&value.type_text).filter(|text| !text.is_empty()))
}

/// `null` where the check does not say.
fn nullable(value: &CatalogValue) -> Value {
    match value.nullability {
        EffectiveNullability::NonNull => Value::Bool(false),
        EffectiveNullability::Nullable => Value::Bool(true),
        EffectiveNullability::Unknown => Value::Null,
    }
}

fn model(model: &CatalogModel) -> Value {
    let keys = (model.keys.iter())
        .map(|key| {
            json_object([
                ("name", json_opt_str(key.name.as_ref())),
                ("fields", texts(&key.fields)),
                ("strict", Value::Bool(key.strict)),
            ])
        })
        .collect();
    let fields = model.fields.as_ref().map_or(Value::Null, |fields| {
        let field = |(name, value): &(String, CatalogValue)| {
            json_object([
                ("name", json_str(name)),
                ("type", type_text(value)),
                ("nullable", nullable(value)),
            ])
        };
        Value::Array(fields.iter().map(field).collect())
    });
    json_object([
        ("module", json_opt_str(model.module.as_ref())),
        ("name", json_str(&model.name)),
        ("exported", Value::Bool(model.exported)),
        ("relation", relation(&model.relation)),
        ("keys", Value::Array(keys)),
        ("fields", fields),
        (
            "members",
            Value::Array(model.members.iter().map(member).collect()),
        ),
        (
            "location",
            _location_to_json_dict(Some(&model.location), None),
        ),
    ])
}

fn cardinality(proof: Option<&CatalogKey>) -> &'static str {
    if proof.is_some() { "one" } else { "many" }
}

fn member(member: &CatalogMember) -> Value {
    let location = _location_to_json_dict(Some(&member.location), None);
    let name = json_str(&member.name);
    match &member.kind {
        CatalogMemberKind::Path {
            target,
            proof,
            reverse_proof,
        } => json_object([
            ("kind", json_str("path")),
            ("name", name),
            ("target", relation(target)),
            ("cardinality", json_str(cardinality(proof.as_ref()))),
            ("proof", key(proof.as_ref())),
            ("reverse", json_str(cardinality(reverse_proof.as_ref()))),
            ("reverse_proof", key(reverse_proof.as_ref())),
            ("location", location),
        ]),
        CatalogMemberKind::Dimension { value, expression } => json_object([
            ("kind", json_str("dimension")),
            ("name", name),
            ("type", type_text(value)),
            ("nullable", nullable(value)),
            ("expression", json_str(expression)),
            ("location", location),
        ]),
        CatalogMemberKind::Measure {
            value,
            expression,
            grain,
            aggregate,
            empty,
            references,
        } => {
            let grain = grain.as_ref().map_or(Value::Null, |(of, by)| {
                json_object([("relation", relation(of)), ("key", key(by.as_ref()))])
            });
            let reference = |read: &CatalogReference| {
                json_object([
                    ("module", json_opt_str(read.module.as_ref())),
                    ("model", json_str(&read.model)),
                    ("name", json_str(&read.name)),
                    ("path", texts(&read.path)),
                ])
            };
            json_object([
                ("kind", json_str("measure")),
                ("name", name),
                ("type", type_text(value)),
                ("nullable", nullable(value)),
                ("expression", json_str(expression)),
                ("grain", grain),
                ("aggregate", json_opt_str(aggregate.as_ref())),
                ("empty", json_opt_str(*empty)),
                (
                    "references",
                    Value::Array(references.iter().map(reference).collect()),
                ),
                ("location", location),
            ])
        }
    }
}

fn lossy(path: &PyStr) -> String {
    String::from_utf8_lossy(path.as_surrogatepass_bytes()).into_owned()
}

pub(crate) fn relation_text(relation: &CatalogRelation) -> String {
    let at = (relation.module.as_ref()).map_or_else(String::new, |at| format!(" ({})", lossy(at)));
    format!("{} {}{at}", relation.kind, relation.name)
}

/// `order_key(o_orderkey)`, or `(o_custkey)` for a derived key.
pub(crate) fn key_text(key: &CatalogKey) -> String {
    let name = key.name.as_deref().unwrap_or_default();
    format!("{name}({})", key.fields.join(", "))
}

fn proof_text(proof: Option<&CatalogKey>) -> String {
    proof.map_or_else(
        || "many".to_owned(),
        |proof| format!("one by {}", key_text(proof)),
    )
}

/// ` : TYPE` of a value, nothing where the check knows no type.
fn typed(name: &str, value: &CatalogValue) -> String {
    match shown_type(&value.type_text, value.nullability).as_str() {
        "" => name.to_owned(),
        shown => format!("{name}: {shown}"),
    }
}

/// The lines of the text form: a line for each model, then one for each key, field and member.
#[must_use]
pub fn catalog_text(models: &[CatalogModel]) -> Vec<String> {
    let mut out = Vec::new();
    for model in models {
        let at = (model.module.as_ref()).map_or_else(String::new, |at| format!("{} ", lossy(at)));
        let exported = if model.exported { ", exported" } else { "" };
        out.push(format!(
            "{at}model {}: {}{exported}",
            model.name,
            relation_text(&model.relation)
        ));
        for key in &model.keys {
            let strict = if key.strict { "" } else { ", may hold None" };
            out.push(format!("  key {}{strict}", key_text(key)));
        }
        match &model.fields {
            Some(fields) => out.extend(
                (fields.iter()).map(|(name, value)| format!("  field {}", typed(name, value))),
            ),
            None => out.push("  fields: not declared".to_owned()),
        }
        out.extend(model.members.iter().map(member_text));
    }
    out
}

fn member_text(member: &CatalogMember) -> String {
    let name = &member.name;
    match &member.kind {
        CatalogMemberKind::Path {
            target,
            proof,
            reverse_proof,
        } => format!(
            "  path {name}: {}, {}; reverse {}",
            relation_text(target),
            proof_text(proof.as_ref()),
            proof_text(reverse_proof.as_ref())
        ),
        CatalogMemberKind::Dimension { value, expression } => {
            format!("  dimension {} = {expression}", typed(name, value))
        }
        CatalogMemberKind::Measure {
            value,
            expression,
            grain,
            ..
        } => {
            let grain = match grain {
                Some((of, by)) => {
                    let by = (by.as_ref())
                        .map_or_else(String::new, |by| format!(" by {}", key_text(by)));
                    format!("grain {}{by}", of.name)
                }
                None => "grain of each measure it reads".to_owned(),
            };
            format!("  measure {} = {expression}; {grain}", typed(name, value))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pietto_cli_text::cli_json::render_json_document;

    fn at(line: i64) -> Arc<SourceLocation> {
        let path = Some(PyStr::from("models/model.pietto"));
        Arc::new(SourceLocation::new(path, line, 5, Some(line), Some(9)))
    }

    fn source(name: &str) -> CatalogRelation {
        CatalogRelation {
            module: Some(PyStr::from("models/sources.pietto")),
            kind: "source".to_owned(),
            name: name.to_owned(),
        }
    }

    fn key(name: Option<&str>, field: &str) -> CatalogKey {
        CatalogKey {
            name: name.map(str::to_owned),
            fields: vec![field.to_owned()],
            strict: true,
        }
    }

    fn value(text: &str, nullability: EffectiveNullability) -> CatalogValue {
        CatalogValue {
            type_text: text.to_owned(),
            nullability,
        }
    }

    /// The `orders` of Q15's TPC-H model, in part.
    fn orders() -> CatalogModel {
        use EffectiveNullability::{NonNull, Unknown};
        let member = |name: &str, line, kind| CatalogMember {
            name: name.to_owned(),
            location: at(line),
            kind,
        };
        let path = |target, proof, reverse_proof| CatalogMemberKind::Path {
            target: source(target),
            proof,
            reverse_proof,
        };
        let order_key = || key(Some("order_key"), "o_orderkey");
        CatalogModel {
            module: Some(PyStr::from("models/model.pietto")),
            name: "orders".to_owned(),
            exported: true,
            location: at(7),
            relation: source("orders"),
            keys: vec![order_key()],
            fields: Some(vec![("o_orderkey".to_owned(), value("Int", NonNull))]),
            members: vec![
                member(
                    "customer",
                    8,
                    path(
                        "customer",
                        Some(key(Some("customer_key"), "c_custkey")),
                        None,
                    ),
                ),
                member("lines", 9, path("lineitem", None, Some(order_key()))),
                member(
                    "order_month",
                    10,
                    CatalogMemberKind::Dimension {
                        value: value("Date", Unknown),
                        expression: "date_trunc(\"month\", o_orderdate)".to_owned(),
                    },
                ),
                member(
                    "order_total",
                    11,
                    CatalogMemberKind::Measure {
                        value: value("Decimal(34, 2)", NonNull),
                        expression: "sum(o_totalprice)".to_owned(),
                        grain: Some((source("orders"), Some(order_key()))),
                        aggregate: Some("sum".to_owned()),
                        empty: Some("0"),
                        references: Vec::new(),
                    },
                ),
                member(
                    "per_order",
                    12,
                    CatalogMemberKind::Measure {
                        value: value("", Unknown),
                        expression: "lines.revenue / order_count".to_owned(),
                        grain: None,
                        aggregate: None,
                        empty: None,
                        references: vec![CatalogReference {
                            module: Some(PyStr::from("models/model.pietto")),
                            model: "lineitem".to_owned(),
                            name: "revenue".to_owned(),
                            path: vec!["lines".to_owned()],
                        }],
                    },
                ),
            ],
        }
    }

    #[test]
    fn the_text_names_each_proof_type_and_grain() {
        assert_eq!(
            catalog_text(&[orders()]).join("\n"),
            "models/model.pietto model orders: source orders (models/sources.pietto), exported\n  \
             key order_key(o_orderkey)\n  \
             field o_orderkey: Int\n  \
             path customer: source customer (models/sources.pietto), one by \
             customer_key(c_custkey); reverse many\n  \
             path lines: source lineitem (models/sources.pietto), many; reverse one by \
             order_key(o_orderkey)\n  \
             dimension order_month: Date (nullability unknown) = \
             date_trunc(\"month\", o_orderdate)\n  \
             measure order_total: Decimal(34, 2) = sum(o_totalprice); grain orders by \
             order_key(o_orderkey)\n  \
             measure per_order = lines.revenue / order_count; grain of each measure it reads"
        );
    }

    #[test]
    fn the_document_says_null_where_nothing_is_known() {
        let document = catalog_document(true, &[orders()], Vec::new(), Vec::new());
        let text = render_json_document(&document).expect("JSON");
        for part in [
            r#""cardinality": "one", "proof": {"name": "customer_key", "fields": ["c_custkey"]}, "reverse": "many", "reverse_proof": null"#,
            r#""cardinality": "many", "proof": null, "reverse": "one", "reverse_proof": {"name": "order_key", "fields": ["o_orderkey"]}"#,
            r#""type": "Date", "nullable": null, "expression": "date_trunc(\"month\", o_orderdate)""#,
            r#""type": "Decimal(34, 2)", "nullable": false, "expression": "sum(o_totalprice)", "grain": {"relation": {"module": "models/sources.pietto", "kind": "source", "name": "orders"}, "key": {"name": "order_key", "fields": ["o_orderkey"]}}, "aggregate": "sum", "empty": "0", "references": []"#,
            r#""type": null, "nullable": null, "expression": "lines.revenue / order_count", "grain": null, "aggregate": null, "empty": null, "references": [{"module": "models/model.pietto", "model": "lineitem", "name": "revenue", "path": ["lines"]}]"#,
        ] {
            assert!(text.contains(part), "{part}\nis not in\n{text}");
        }
    }

    const TPCH: &str = "shape Customer:\n    c_custkey: Int\n    customer_key = unique(c_custkey)\n\n\
        shape Order:\n    o_orderkey: Int\n    o_custkey: Int\n    o_totalprice: Decimal(15, 2)\n    \
        order_key = unique(o_orderkey)\n\n\
        type Cents = Decimal(15, 2)\n\ntype Price = Cents\n\n\
        shape Line:\n    l_orderkey: Int\n    l_price: Price | None\n    l_open: Bool\n\n\
        source customer: Customer = postgres.table(\"customer\")\n\
        source orders: Order = postgres.table(\"orders\")\n\
        source lineitem: Line = postgres.table(\"lineitem\")\n\n\
        model orders:\n    \
            customer = customer on orders.o_custkey == customer.c_custkey\n    \
            lines = lineitem on lines.l_orderkey == orders.o_orderkey\n    \
            buyer = customer.key + 0\n    \
            order_count = count()\n    \
            sum = sum(o_totalprice)\n    \
            average = sum/order_count  # twice sum\n    \
            twice = orders.sum + sum\n    \
            per_order = lines.revenue / order_count\n    \
            revenue = lines.revenue + lines.revenue\n    \
            open = any(lines.o_totalprice > 5 for lines in group)\n    \
            buyers = count_distinct(o_custkey)\n    \
            most = max(o_totalprice)\n    \
            larger = max(sum, order_count)\n    \
            same = sum\n    \
            whole = total(count())\n\n\
        model lineitem:\n    \
            order = orders on lineitem.l_orderkey == order.o_orderkey\n    \
            price = l_price\n    \
            revenue = sum(\n        l_price\n        * 2)\n    \
            share = revenue / total(revenue)\n\n\
        model customer:\n    key = c_custkey\n";

    #[test]
    fn a_catalog_reads_the_facts_of_the_check() {
        use crate::_editor_facts::single_file_editor_facts;
        use pietto_semantic::semantic::{analyzer::analyze, typed_places::keeping_types};
        let parsed = pietto_syntax::parser_api::parse_source(TPCH, None);
        let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
        let (semantic, types) = keeping_types(|| analyze(&mut ast, script, None));
        let known = (&*semantic, &types);
        let facts = single_file_editor_facts(&ast, (script, &[], TPCH), known, None);
        assert_eq!(semantic.diagnostics, []);
        let shown = catalog(&CatalogInput {
            ast: &ast,
            models: &semantic.models,
            types: &types,
            aliases: Some(&semantic.model.type_expansions),
            modules: HashMap::from([(None, (facts, TPCH))]),
            path: None,
        });
        assert_eq!(
            catalog_text(&shown).join("\n"),
            "model orders: source orders\n  \
             key order_key(o_orderkey)\n  \
             field o_orderkey: Int\n  \
             field o_custkey: Int\n  \
             field o_totalprice: Decimal(15, 2)\n  \
             path customer: source customer, one by customer_key(c_custkey); reverse many\n  \
             path lines: source lineitem, many; reverse one by order_key(o_orderkey)\n  \
             dimension buyer: Int | None = customer.key + 0\n  \
             measure order_count: Int = count(); grain orders by order_key(o_orderkey)\n  \
             measure sum: Decimal(34, 2) = sum(o_totalprice); \
             grain orders by order_key(o_orderkey)\n  \
             measure average: Decimal(38, 12) | None = sum / order_count; grain orders by order_key(o_orderkey)\n  \
             measure twice: Decimal(35, 2) = orders.sum + sum; grain orders by order_key(o_orderkey)\n  \
             measure per_order: Decimal(38, 12) | None = lines.revenue / order_count; grain of each measure it reads\n  \
             measure revenue: Decimal(36, 2) = lines.revenue + lines.revenue; grain lineitem\n  \
             measure open: Bool = any(lines.o_totalprice > 5 for lines in group); \
             grain orders by order_key(o_orderkey)\n  \
             measure buyers: Int = count_distinct(o_custkey); \
             grain orders by order_key(o_orderkey)\n  \
             measure most: Decimal(15, 2) | None = max(o_totalprice); \
             grain orders by order_key(o_orderkey)\n  \
             measure larger: Decimal(34, 2) = max(sum, order_count); grain orders by order_key(o_orderkey)\n  \
             measure same: Decimal(34, 2) = sum; grain orders by order_key(o_orderkey)\n  \
             measure whole: Int = total(count()); grain orders by order_key(o_orderkey)\n\
             model lineitem: source lineitem\n  \
             field l_orderkey: Int\n  \
             field l_price: Decimal(15, 2) | None\n  \
             field l_open: Bool\n  \
             path order: source orders, one by order_key(o_orderkey); reverse many\n  \
             dimension price: Decimal(15, 2) | None = l_price\n  \
             measure revenue: Decimal(35, 2) = sum(l_price * 2); grain lineitem\n  \
             measure share: Decimal(38, 12) | None = revenue / total(revenue); grain lineitem\n\
             model customer: source customer\n  \
             key customer_key(c_custkey)\n  \
             field c_custkey: Int\n  \
             dimension key: Int = c_custkey"
        );
        let read = |model: usize, name: &str| {
            let member = (shown[model].members.iter()).find(|member| member.name == name);
            let CatalogMemberKind::Measure {
                references,
                aggregate,
                empty,
                ..
            } = &member.expect("a member").kind
            else {
                panic!("{name} is a measure")
            };
            let reference = |read: &CatalogReference| {
                let path = read.path.join(".");
                format!("{path}>{}.{}", read.model, read.name)
            };
            let references: Vec<_> = references.iter().map(reference).collect();
            (references.join(" "), aggregate.as_deref(), *empty)
        };
        let known = |references: &str, aggregate, empty| (references.to_owned(), aggregate, empty);
        assert_eq!(read(0, "order_count"), known("", Some("count"), Some("0")));
        assert_eq!(read(0, "sum"), known("", Some("sum"), Some("0")));
        assert_eq!(
            read(0, "average"),
            known(">orders.sum >orders.order_count", None, None)
        );
        assert_eq!(read(0, "twice"), known(">orders.sum", None, None));
        assert_eq!(
            read(0, "revenue"),
            known("lines>lineitem.revenue", None, None)
        );
        // `lines` is the row of the group there, and no path.
        assert_eq!(read(0, "open"), known("", Some("any"), Some("false")));
        assert_eq!(
            read(0, "buyers"),
            known("", Some("count_distinct"), Some("0"))
        );
        assert_eq!(read(0, "most"), known("", Some("max"), None));
        // The larger of two values is no aggregate.
        assert_eq!(
            read(0, "larger"),
            known(">orders.sum >orders.order_count", None, None)
        );
        assert_eq!(read(1, "share"), known(">lineitem.revenue", None, None));
    }

    #[test]
    fn a_derived_key_that_holds_another_is_left_out() {
        use pietto_semantic::semantic::total_order::{RowFieldFact, RowRule};
        let field = |(name, may_be_none): (&str, bool)| {
            let fact = RowFieldFact {
                may_be_none,
                type_name: Some("Int".to_owned()),
                digits: Default::default(),
            };
            (name.to_owned(), fact)
        };
        let rule = |given: &[&str]| {
            let given = given.iter().map(|name| (*name).to_owned()).collect();
            RowRule::key(given, false, Vec::new())
        };
        let rows = RowFacts {
            fields: [("a", false), ("b", true), ("c", false)]
                .into_iter()
                .map(field)
                .collect(),
            rules: vec![
                rule(&["a", "b"]),
                rule(&["b"]),
                rule(&["a", "c"]),
                rule(&["b"]),
                rule(&["outer.k", "a"]),
            ],
            ..RowFacts::default()
        };
        let keys = catalog_keys(&Ast::new(), &rows, None);
        let shown: Vec<_> = (keys.iter())
            .map(|key| (key.name.is_none(), key_text(key), key.strict))
            .collect();
        assert_eq!(
            shown,
            [
                (true, "(b)".to_owned(), false),
                (true, "(a, c)".to_owned(), true)
            ]
        );
    }

    #[test]
    fn selectors_are_exact_and_combine() {
        let count = |module: Option<&str>, name: Option<&str>| {
            let (module, name) = (module.map(PyStr::from), name.map(PyStr::from));
            selected(vec![orders()], module.as_ref(), name.as_ref()).len()
        };
        let own = Some("models/model.pietto");
        assert_eq!(count(None, None), 1);
        assert_eq!(count(own, Some("orders")), 1);
        assert_eq!(count(own, Some("order")), 0);
        assert_eq!(count(Some("model.pietto"), Some("orders")), 0);
    }

    #[test]
    fn an_expression_stands_on_one_line_as_fmt_writes_it() {
        let texts = [
            ("sum( a*( 1-b ) )", "sum(a * (1 - b))"),
            (
                "sum(\n        a  # each\n        if t else None\n    )",
                "sum(a if t else None)",
            ),
            ("order_total/order_count", "order_total / order_count"),
            // No expression: shown as it is.
            ("a b", "a b"),
        ];
        let (written, shown): (Vec<_>, Vec<_>) = texts.into_iter().unzip();
        assert_eq!(expression_texts(&written), shown);
        assert_eq!(expression_texts(&written[..3]), shown[..3]);
        assert!(expression_texts(&[]).is_empty());
    }

    /// Each parse has a thread of its own, which waits for a turn on a busy host.
    #[test]
    fn many_expressions_take_few_parses() {
        let next_thread = || {
            let id = std::thread::spawn(|| std::thread::current().id()).join();
            let id = format!("{:?}", id.unwrap());
            let number = id.trim_matches(|c: char| !c.is_ascii_digit());
            number.parse::<u64>().unwrap()
        };
        let before = next_thread();
        assert_eq!(expression_texts(&["a+1"; 400]), ["a + 1"; 400]);
        assert!(next_thread() - before < 400);
    }
}
