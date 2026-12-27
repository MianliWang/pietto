//! The premises of a relation's lineage (Q16b (4)): the rules of the stored data that its check
//! relies on, by the names that `emit-sql --kind check` gives them, and the declared checks by
//! which its INNER JOINs keep rows.
//!
//! The check's own proofs say which keys they rest on (`pietto_semantic::semantic::premises`, a
//! project's `project_reliances`); [`PremiseFacts`] names them for the lineage builder, which
//! adds the fields and the JOINs that it walks.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CheckRuleDef, Id, NodeId, Script, SelectFrom, SourceDef, Span};
use pietto_semantic::semantic::data_rules::{
    FileFacts as RowFacts, RuleKind, coverage, not_null_name, unique_name,
};
use pietto_semantic::semantic::model::{EffectiveNullability, SemanticModel};
use pietto_semantic::semantic::premises::{PremiseRole, Reliance, SourceKey, add_role};

use crate::_metadata::lineage::{
    FileFacts, Found, Incomplete, Leaf, LineageFacts, MemberReads, Namespace, Place, file_relations,
};

/// The proof of a check of the coverage form: an INNER JOIN keeps each row of its subject.
const ROW_PRESERVATION: &str = "row_preservation";

/// A rule of the stored data, as `emit-sql --kind check` names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    pub kind: RuleKind,
    /// Of the module that declares it.
    pub place: Place,
    pub name: String,
    /// The relation whose rows it constrains, by its name in that module.
    pub subject: String,
    pub fields: Vec<String>,
}

/// The place of a rule: those of each source in the order of the rule catalog, then the checks.
type Order = (usize, usize, u32, u32);

/// A rule that a relation relies on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Premise {
    pub rule: Arc<Rule>,
    /// What for, in the order of [`PremiseRole`]; none for a check, which no proof of a statement
    /// reads.
    pub roles: Vec<PremiseRole>,
    order: Order,
}

impl Premise {
    /// The premises of several queries together, once per rule in catalog order.
    pub fn merged<'a>(reads: impl IntoIterator<Item = &'a Self>) -> Vec<Self> {
        let mut premises = Premises::default();
        for read in reads {
            premises.add(read);
        }
        premises.listed()
    }

    /// The words for what the relation relies on the rule for.
    pub fn proofs(&self) -> Vec<&'static str> {
        if self.rule.kind == RuleKind::Check {
            return vec![ROW_PRESERVATION];
        }
        self.roles.iter().map(|role| role.value()).collect()
    }
}

/// What declared checks say of an INNER JOIN: it keeps each row of `input` that reaches it.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Preservation {
    /// By its name in the text of the JOIN, whose other input may read the same relation.
    pub input: String,
    /// Each check that says so, at least one.
    pub checks: Vec<Premise>,
}

/// Premises, each rule once, in order.
#[derive(Default)]
pub(crate) struct Premises(BTreeMap<Order, Premise>);

impl Premises {
    pub(crate) fn add(&mut self, premise: &Premise) {
        let found = self.0.entry(premise.order).or_insert_with(|| Premise {
            roles: Vec::new(),
            ..premise.clone()
        });
        for role in &premise.roles {
            add_role(&mut found.roles, *role);
        }
    }

    pub(crate) fn listed(self) -> Vec<Premise> {
        self.0.into_values().collect()
    }
}

/// A declared check of the coverage form that admits no row without a match, with the declarations
/// it names.
struct Covering {
    premise: Premise,
    relationship: NodeId,
    child: Found,
    parent: Found,
}

/// One source of a check, in the order of the rule catalog: where it is declared, its node as the
/// check's proofs name it, and its fields, each with whether it is never None.
pub struct Source {
    pub place: Place,
    pub node: Id<SourceDef>,
    pub fields: Vec<(String, bool)>,
}

/// What the lineage builder reads of one check for the premises of its relations.
#[derive(Default)]
pub struct PremiseFacts {
    non_null: HashMap<Leaf, Premise>,
    /// The keys that the proofs of each table and query rely on, by its declaration as the
    /// builder walks it.
    keys: HashMap<NodeId, Vec<Premise>>,
    checks: Vec<Covering>,
}

impl PremiseFacts {
    /// `relied` holds the keys that the proofs of each table and query rely on, by its declaration
    /// as the builder walks it; `ast` holds these and the `sources`. `declared` holds the checks as
    /// the author wrote them, in their own arena, which `facts` resolves, and `never` says whether
    /// an output of the table or query found there is never None.
    ///
    /// # Errors
    /// [`Incomplete`] for a key of another check's source: a defect.
    pub fn new<'k>(
        ast: &Ast,
        sources: &[Source],
        relied: impl IntoIterator<Item = (NodeId, &'k [Reliance<SourceKey>])>,
        (declared, checks): (&Ast, &[(Place, Id<CheckRuleDef>)]),
        never: &dyn Fn(&Found, &str) -> bool,
        facts: &dyn LineageFacts,
    ) -> Result<Self, Incomplete> {
        let mut found = Self::default();
        let mut positions = HashMap::new();
        for (position, source) in sources.iter().enumerate() {
            positions.insert(source.node, position);
            let name = &ast.get(source.node).name;
            for (at, (field, _)) in (0..).zip(&source.fields).filter(|(_, (_, never))| *never) {
                let rule = Rule {
                    kind: RuleKind::NotNull,
                    place: source.place.clone(),
                    name: not_null_name(name, field),
                    subject: name.clone(),
                    fields: vec![field.clone()],
                };
                let leaf = Leaf {
                    place: source.place.clone(),
                    source: name.clone(),
                    field: field.clone(),
                };
                let premise = Premise {
                    rule: Arc::new(rule),
                    roles: vec![PremiseRole::Read],
                    order: (position, 0, at, 0),
                };
                found.non_null.insert(leaf, premise);
            }
        }
        for (relation, keys) in relied {
            for Reliance { subject, roles } in keys {
                let (source, key) = (ast.get(subject.0), ast.get(subject.1));
                let position = positions.get(&subject.0);
                let Some((position, declared)) =
                    position.and_then(|&position| Some((position, sources.get(position)?)))
                else {
                    return Err(Incomplete(format!("the key {}.{}", source.name, key.name)));
                };
                let rule = Rule {
                    kind: RuleKind::Unique,
                    place: declared.place.clone(),
                    name: unique_name(&source.name, &key.name),
                    subject: source.name.clone(),
                    fields: key.field_names.clone(),
                };
                found.keys.entry(relation).or_default().push(Premise {
                    rule: Arc::new(rule),
                    roles: roles.clone(),
                    // The keys of one shape stand in one text.
                    order: (position, 1, key.span.line, key.span.column),
                });
            }
        }
        for (at, (place, check)) in (0..).zip(checks) {
            let named = |namespace, name: &str| facts.lookup(place, namespace, name);
            let relationship = |name: &str| {
                let found = named(Namespace::Relationship, name)?;
                declared.cast(found.node)
            };
            let Some(states) = coverage(declared, &relationship, *check) else {
                continue;
            };
            let node = declared.get(*check);
            let SelectFrom::FromClause(from) = declared.get(node.body).from_clause else {
                continue;
            };
            let subject = &declared.get(from).source_name;
            let (Some(relationship), Some(child), Some(parent)) = (
                named(Namespace::Relationship, &states.relationship),
                named(Namespace::Relation, subject),
                named(Namespace::Relation, &states.parent),
            ) else {
                continue;
            };
            // A None that the check lets pass is a row without a match.
            let admitted = states.guarded.iter().any(|field| {
                let leaf = Leaf {
                    place: child.place.clone(),
                    source: name_of(declared, &child).unwrap_or_default().to_owned(),
                    field: field.clone(),
                };
                !found.non_null.contains_key(&leaf) && !never(&child, field)
            });
            if admitted {
                continue;
            }
            let rule = Rule {
                kind: RuleKind::Check,
                place: place.clone(),
                name: node.name.clone(),
                subject: subject.clone(),
                fields: states.fields.into_iter().map(|(field, _)| field).collect(),
            };
            found.checks.push(Covering {
                premise: Premise {
                    rule: Arc::new(rule),
                    roles: Vec::new(),
                    order: (usize::MAX, 0, at, 0),
                },
                relationship: relationship.node,
                child,
                parent,
            });
        }
        Ok(found)
    }

    /// Of one single file: `script` as parsed and the model of its check.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn of_file(
        ast: &Ast,
        script: Id<Script>,
        model: &SemanticModel,
    ) -> Result<Self, Incomplete> {
        let sources: Vec<Source> = (model.source_row_schemas.iter())
            .map(|(source, schema)| Source {
                place: Place::default(),
                node: *source,
                fields: (schema.fields.values())
                    .map(|field| {
                        let never = field.nullability == EffectiveNullability::NonNull;
                        (field.name.clone(), never)
                    })
                    .collect(),
            })
            .collect();
        let relations = Relations::new(ast, script);
        let relied = model.reliances.iter().filter_map(|(definition, keys)| {
            let relation = relations.holding(ast.node(definition.raw()).span()?)?;
            Some((relation, &keys[..]))
        });
        let checks: Vec<_> = pietto_semantic::semantic::data_rules::checks(ast, script)
            .into_iter()
            .map(|check| (Place::default(), check))
            .collect();
        let facts = FileFacts {
            ast,
            script,
            members: MemberReads::new(),
        };
        let rows = RowFacts { model, script };
        let never = |relation: &Found, field: &str| {
            (name_of(ast, relation).and_then(|name| rows.row(name)))
                .and_then(|row| row.fields.get(field))
                .is_some_and(|field| field.nullability == EffectiveNullability::NonNull)
        };
        Self::new(ast, &sources, relied, (ast, &checks), &never, &facts)
    }

    /// That `leaf` is never None, where its source says so.
    pub(crate) fn non_null(&self, leaf: &Leaf) -> Option<&Premise> {
        self.non_null.get(leaf)
    }

    /// The keys that the proofs of `relation` itself rely on.
    pub(crate) fn keys(&self, relation: NodeId) -> &[Premise] {
        self.keys.get(&relation).map_or(&[], Vec::as_slice)
    }

    /// The checks by which each row of the relation `child` has a match in `parent` by
    /// `relationship`.
    pub(crate) fn covering(
        &self,
        ast: &Ast,
        relationship: NodeId,
        child: (&Place, &str),
        parent: (&Place, &str),
    ) -> Vec<Premise> {
        let is = |found: &Found, (place, name): (&Place, &str)| {
            found.place == *place && name_of(ast, found) == Some(name)
        };
        (self.checks.iter())
            .filter(|check| {
                check.relationship == relationship
                    && is(&check.child, child)
                    && is(&check.parent, parent)
            })
            .map(|check| check.premise.clone())
            .collect()
    }
}

/// The name of a relation that `ast` holds.
fn name_of<'a>(ast: &'a Ast, relation: &Found) -> Option<&'a str> {
    ast.node(relation.node).text_field("name")
}

/// The tables and queries of one script by where they are declared.
pub struct Relations(BTreeMap<(u32, u32), NodeId>);

impl Relations {
    pub fn new(ast: &Ast, script: Id<Script>) -> Self {
        let relations = file_relations(ast, script).into_iter();
        Self(
            relations
                .filter_map(|node| {
                    let span = ast.node(node).span()?;
                    Some(((span.line, span.column), node))
                })
                .collect(),
        )
    }

    /// The table or query whose text holds `span`: a check analyses one written as steps as one
    /// relation for each step.
    pub fn holding(&self, span: &Span) -> Option<NodeId> {
        let at = (span.line, span.column);
        self.0.range(..=at).next_back().map(|(_, node)| *node)
    }
}
