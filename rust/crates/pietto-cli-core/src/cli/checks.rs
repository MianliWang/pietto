//! `emit-sql FILE --kind check`: the statements of the data rules of one checked file, or of those
//! that one of its tables or queries relies on.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, EnumDef, Id, Script, Span};
use pietto_cli_text::cli_json::{self, EmittedCheck, OutputStatus};
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};
use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR, SourceIR, StaticValue};
use pietto_metadata::_metadata::lineage::{
    FileFacts as FileLineage, Incomplete, LineageBuilder, Place, file_relations, member_fields,
};
use pietto_metadata::_metadata::lineage_premises::{Premise, PremiseFacts};
use pietto_semantic::semantic::data_rules::{
    BATCH_NODES, CheckForm, DataRule, FileFacts, RuleKind, ViolationQueries, Violations,
    data_rules, violation_queries,
};
use pietto_semantic::semantic::model::CheckMode;
use pietto_semantic::semantic::premises::PremiseRole;
use pietto_sql::sql::check_shapes::{CheckBody, CheckRule, CheckTarget, emit_checks};
use pietto_sql::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use pietto_sql::sql::postgres::OUTPUT_LIMIT_BYTES;
use pyvalue::{PyStr, pycat};

use super::{_emitted, _has_errors, Analysed, Out, analyse, file_with_measures};

/// The rules that `--kind check` selected, and their statements.
pub(super) struct Emission {
    /// A count and a rows artifact for each rule, or the refusals.
    pub(super) result: SqlResult,
    /// What `--name` selected: `check`, `table` or `query`.
    owner: String,
    rules: Vec<DataRule>,
    /// How the selected table or query relies on each rule.
    roles: Vec<Vec<PremiseRole>>,
    sources: Vec<Arc<SourceIR>>,
}

/// The statements of every rule of `script`, which `analysed` checked, in catalog order: of all, of
/// the rule `name`, or of those that the table or query `name` relies on. `Err` carries the usage
/// error of a name that none of them has. The rules are analysed and emitted in batches, so that
/// the output limit bounds the work too, but for rules that the target refuses: each costs as much
/// as one that it takes, and adds nothing to the output. `source` is the text of the file.
pub(super) fn emit(
    analysed: Analysed,
    script: Id<Script>,
    source: Option<&str>,
    dialect: &str,
    check_mode: Option<CheckMode>,
    name: Option<&PyStr>,
) -> Result<Emission, PyStr> {
    if pietto_sql::sql::warehouse::Dialect::named(dialect).is_some() {
        return Err("Warehouse SQL compilation accepts tables and queries only.".into());
    }
    let mut emission = Emission {
        result: refused(&[]),
        owner: RuleKind::Check.value().to_owned(),
        rules: Vec::new(),
        roles: Vec::new(),
        sources: Vec::new(),
    };
    let mut rules = catalog(&analysed, script);
    match name {
        Some(name) if rules.iter().any(|rule| name == rule.name.as_str()) => {
            rules.retain(|rule| name == rule.name.as_str());
        }
        Some(name) => {
            let Some(relied) = premises(&analysed, script, name)? else {
                return Err(pycat!(
                    "--name ",
                    name,
                    ": the file has no data rule, table or query of this name"
                ));
            };
            // A statement that the target refuses is no statement to check.
            if let Some(refusals) = refusals(&analysed, script, source, dialect, name, &relied) {
                emission.result = refused(&refusals);
                return Ok(emission);
            }
            rules.retain(|rule| {
                let roles = relied.roles(rule);
                let selected = roles.is_some();
                emission.roles.extend(roles);
                selected
            });
            emission.owner = relied.kind;
        }
        None => {}
    }
    // A rule that no statement selected has no role.
    emission.roles.resize(rules.len(), Vec::new());
    let Analysed {
        nodes, semantic, ..
    } = analysed;
    let facts = FileFacts {
        model: &semantic.model,
        script,
    };
    let limit = nodes.len().max(BATCH_NODES);
    let mut rest = rules.as_slice();
    loop {
        let mut copy = nodes.clone();
        let queries = violation_queries(&mut copy, script, &facts, rest, limit, false, false);
        let (batch, later) = rest.split_at(queries.queries.len());
        if !emission.add(copy, script, &queries, batch, dialect, check_mode) || later.is_empty() {
            break;
        }
        rest = later;
    }
    emission.rules = rules;
    Ok(emission)
}

fn catalog(analysed: &Analysed, script: Id<Script>) -> Vec<DataRule> {
    let facts = FileFacts {
        model: &analysed.semantic.model,
        script,
    };
    let analysed_script = analysed.semantic.script.unwrap_or(script);
    data_rules(&analysed.nodes, analysed_script, &facts, script)
}

/// The facts of the stored data that one table or query relies on.
struct Premises {
    kind: String,
    /// The declarations of the relations that it reads, and its own.
    read: Vec<Span>,
    /// The premises of its lineage.
    premises: Vec<Premise>,
}

impl Premises {
    /// Whether the declaration of a relation that it reads, or its own, is at this place.
    fn covers(&self, line: i64, column: i64) -> bool {
        self.read.iter().any(|span| {
            (i64::from(span.line), i64::from(span.column)) <= (line, column)
                && (line, column) < (i64::from(span.end_line), i64::from(span.end_column))
        })
    }

    /// How the statement relies on `rule`; `None` where it does not. No statement relies on a
    /// declared check.
    fn roles(&self, rule: &DataRule) -> Option<Vec<PremiseRole>> {
        (self.premises.iter())
            .find(|premise| premise.rule.kind == rule.kind && premise.rule.name == rule.name)
            .filter(|_| rule.kind != RuleKind::Check)
            .map(|premise| premise.roles.clone())
    }
}

/// What the table or query `name` of `script` relies on, with the relations it reads; `None` where
/// the file has no such relation.
fn premises(
    analysed: &Analysed,
    script: Id<Script>,
    name: &PyStr,
) -> Result<Option<Premises>, PyStr> {
    let nodes = &analysed.nodes;
    let Some(owner) = (file_relations(nodes, script).into_iter()).find(|node| {
        nodes
            .node(*node)
            .text_field("name")
            .is_some_and(|own| name == own)
    }) else {
        return Ok(None);
    };
    let facts = FileLineage {
        ast: nodes,
        script,
        members: member_fields(&analysed.semantic.model.model_reads),
    };
    let incomplete = |error: Incomplete| pycat!("--name ", name, ": ", error.0);
    let premises =
        PremiseFacts::of_file(nodes, script, &analysed.semantic.model).map_err(incomplete)?;
    let mut builder = LineageBuilder::new(nodes, &facts).premised(&premises);
    let relation = builder
        .relation(owner, &Place::default())
        .map_err(incomplete)?;
    Ok(Some(Premises {
        kind: relation.kind.clone(),
        read: (builder.into_built().keys())
            .map(|node| pietto_semantic::py::span(nodes, *node).clone())
            .collect(),
        premises: relation.premises.clone(),
    }))
}

/// Why `emit-sql` without `--kind` has no SQL for the table or query `name`; `None` where it has.
fn refusals(
    analysed: &Analysed,
    script: Id<Script>,
    source: Option<&str>,
    dialect: &str,
    name: &PyStr,
    relied: &Premises,
) -> Option<Vec<Arc<Diagnostic>>> {
    let built = analysed.build_ir();
    let Some(ir) = (built.ir.as_ref()).filter(|_| !_has_errors(&built.diagnostics)) else {
        return Some(built.diagnostics.clone());
    };
    let (blocks, nodes) = (analysed.blocks.as_ref(), &analysed.nodes);
    let model = &analysed.semantic.model;
    let emitted = _emitted(dialect, ir, blocks, nodes, script, source, model);
    if (emitted.artifacts.iter()).any(|artifact| name == artifact.name.as_str()) {
        return None;
    }
    // Another relation's refusal is none of this one's.
    let own: Vec<_> = (emitted.diagnostics.iter())
        .filter(|item| relied.covers(item.location.line, item.location.column))
        .cloned()
        .collect();
    Some(if own.is_empty() {
        emitted.diagnostics
    } else {
        own
    })
}

/// No artifact, and the errors of `diagnostics`: the warnings are those of the file's own analysis.
fn refused(diagnostics: &[Arc<Diagnostic>]) -> SqlResult {
    SqlResult {
        artifacts: Vec::new(),
        diagnostics: (diagnostics.iter())
            .filter(|item| item.severity == Severity::Error)
            .cloned()
            .collect(),
    }
}

/// What violates `rule`, with the relations of `ir` that it reads.
fn body(
    nodes: &Ast,
    ir: &ScriptIR,
    sources: &[Arc<SourceIR>],
    rule: &DataRule,
    query: Option<&Violations>,
) -> Option<CheckBody> {
    if let Some(query) = query {
        return Some(CheckBody::Query {
            rows: relation(ir, &query.rows)?,
            body: match &query.body {
                Some(body) => Some(relation(ir, body)?),
                None => None,
            },
        });
    }
    let source = source(sources, &rule.subject)?;
    match rule.kind {
        RuleKind::NotNull => Some(CheckBody::NotNull {
            source,
            field: rule.fields.first()?.clone(),
        }),
        RuleKind::Unique => Some(CheckBody::Unique {
            source,
            fields: rule.fields.clone(),
        }),
        RuleKind::Enum => {
            let labels = nodes.cast::<EnumDef>(rule.declaration)?;
            Some(CheckBody::Enum {
                source,
                field: rule.fields.first()?.clone(),
                labels: nodes.get(labels).members.clone(),
            })
        }
        RuleKind::Check => {
            let coverage = rule.coverage.as_ref()?;
            Some(CheckBody::References {
                source,
                parent: self::source(sources, &coverage.parent)?,
                fields: coverage.fields.clone(),
                guarded: coverage.guarded.clone(),
                keyed: coverage.keyed,
            })
        }
        RuleKind::ShapeCheck | RuleKind::TypeEnsure | RuleKind::Domain => None,
    }
}

fn source(sources: &[Arc<SourceIR>], name: &str) -> Option<Arc<SourceIR>> {
    sources.iter().find(|source| source.name == name).cloned()
}

fn relation(ir: &ScriptIR, name: &str) -> Option<Arc<RelationIR>> {
    ir.definitions
        .iter()
        .find_map(|definition| match definition {
            DefinitionIR::RelationIR(relation) if relation.name == name => Some(relation.clone()),
            _ => None,
        })
}

impl Emission {
    /// Add the statements of `rules`, whose queries `queries` holds in `nodes`; false where no rule
    /// may follow them: an analysis refuses a query, or the SQL passes the output limit.
    fn add(
        &mut self,
        nodes: Ast,
        script: Id<Script>,
        queries: &ViolationQueries,
        rules: &[DataRule],
        dialect: &str,
        check_mode: Option<CheckMode>,
    ) -> bool {
        if _has_errors(&queries.diagnostics) {
            self.result = refused(&queries.diagnostics);
            return false;
        }
        let analysed = analyse(nodes, queries.script, check_mode, true);
        if _has_errors(&analysed.semantic.diagnostics) {
            self.result = refused(&analysed.semantic.diagnostics);
            return false;
        }
        let built = analysed.build_ir();
        let Some(ir) = (built.ir.as_ref()).filter(|_| !_has_errors(&built.diagnostics)) else {
            self.result = refused(&built.diagnostics);
            return false;
        };
        self.sources = (ir.definitions.iter())
            .filter_map(|definition| match definition {
                DefinitionIR::SourceIR(source) => Some(source.clone()),
                _ => None,
            })
            .collect();
        let mut stated = Vec::new();
        for (rule, query) in rules.iter().zip(&queries.queries) {
            let span = pietto_semantic::py::span(&analysed.nodes, rule.declaration);
            let location = pietto_semantic::py::location(span);
            let body = body(&analysed.nodes, ir, &self.sources, rule, query.as_ref());
            let Some(body) = body else {
                // Neither the catalog nor the analysis leaves a rule without its relations.
                self.result = refused(&[Arc::new(Diagnostic {
                    code: "PIE-B1000".to_owned(),
                    severity: Severity::Error,
                    message: format!("SQL emission lost the relations of rule {}", rule.name)
                        .into(),
                    location,
                    suggestion: None,
                    fixes: Vec::new(),
                    related: Vec::new(),
                })]);
                return false;
            };
            stated.push(CheckRule {
                kind: rule.kind.value(),
                name: rule.name.clone(),
                location,
                body,
            });
        }
        let (digits, constant);
        let blocks = file_with_measures(analysed.blocks.as_ref(), &analysed.semantic.model);
        let target = match dialect {
            "sqlite" => {
                constant = (analysed.nodes.get(script).constants.first())
                    .map(|&item| analysed.nodes.get(item).name.clone());
                CheckTarget::Sqlite(constant.as_deref(), &blocks)
            }
            "mysql" => {
                digits = analysed.semantic.model.declared_digits(&analysed.nodes);
                CheckTarget::MySql(&digits, &blocks)
            }
            _ => CheckTarget::Postgres(&blocks),
        };
        let more = emit_checks(ir, target, &stated, OUTPUT_LIMIT_BYTES, &mut self.result);
        if let Some(blocks) = &analysed.blocks {
            blocks.public_diagnostics(&mut self.result.diagnostics);
        }
        more
    }

    /// The artifacts as text output names them: `KIND NAME`, its count, then `KIND NAME rows`.
    pub(super) fn listed(&self) -> Vec<Arc<SqlArtifact>> {
        let kinds: HashMap<&str, &str> = (self.rules.iter())
            .map(|rule| (rule.name.as_str(), rule.kind.value()))
            .collect();
        self.result
            .artifacts
            .iter()
            .map(|artifact| {
                let kind = kinds.get(artifact.name.as_str()).copied();
                let kind = kind.unwrap_or(artifact.kind.value());
                let rows = match artifact.kind {
                    SqlArtifactKind::CheckRows => " rows",
                    _ => "",
                };
                Arc::new(SqlArtifact {
                    name: format!("{kind} {}{rows}", artifact.name),
                    ..(**artifact).clone()
                })
            })
            .collect()
    }

    /// Write the document `pietto.check-emission.v1` of an emission that refused nothing.
    pub(super) fn print_json(
        &self,
        path: &PyStr,
        dialect: &str,
        name: Option<&PyStr>,
        diagnostics: &[Arc<Diagnostic>],
        output: Option<&OutputStatus>,
    ) -> Out<()> {
        let checks: Vec<EmittedCheck<'_>> = self
            .rules
            .iter()
            .zip(&self.roles)
            .zip(self.result.artifacts.as_chunks::<2>().0)
            .map(|((rule, roles), [count, rows])| EmittedCheck {
                name: &rule.name,
                kind: rule.kind.value(),
                form: rule.form.map(CheckForm::value),
                source: &rule.subject,
                relation: self.table(&rule.subject),
                fields: &rule.fields,
                roles: roles.iter().map(|role| role.value()).collect(),
                sql: &count.sql,
                rows_sql: &rows.sql,
            })
            .collect();
        super::_write_json(&cli_json::check_emission_to_json_dict(
            StrOrPath::Path(path),
            dialect,
            (&self.owner, name),
            &checks,
            diagnostics,
            output,
        ))
    }

    /// The schema and name of the table that the source `name` reads; `None` for a relation.
    fn table(&self, name: &str) -> Option<(Option<String>, String)> {
        let source = source(&self.sources, name)?;
        let [StaticValue::Str(table)] = source.connector.arguments.as_slice() else {
            return None;
        };
        Some(match table.split_once('.') {
            Some((schema, name)) => (Some(schema.to_owned()), name.to_owned()),
            None => (None, table.to_string()),
        })
    }
}
