//! Rule set `v2` of a file: each statement from the program that `needed_rows` changed for it, in
//! place of the authored one where both have the same columns.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, Script};
use pietto_project_core::_project::file_relations::FileRelations;
use pietto_semantic::py::{SourceDefOrTableDefOrQueryDef as Relation, TableDefOrQueryDef};
use pietto_semantic::semantic::model::{CheckMode, SemanticModel};
use pietto_semantic::semantic::needed_rows::{
    At, Change, Declarations, FileProgram, Form, Once, Server, check_changed, check_read_once,
    first_written, needed_rows, only_adds, only_reads_once, read_once, read_relations, with_added,
    with_one_read,
};
use pietto_semantic::semantic::premises::SourceKey;
use pietto_semantic::semantic::source_connectors::is_set;
use pietto_sql::sql::model::{SqlArtifact, SqlResult};

use super::{Analysed, emitted_file};

/// `authored`, with each statement whose program computes more than its result needs written from
/// a program that does not; `written` is the file as its author wrote it, with its checks.
pub(super) fn needed(
    analysed: &Analysed,
    written: Id<Script>,
    dialect: &str,
    check_mode: Option<CheckMode>,
    mut authored: SqlResult,
) -> SqlResult {
    let Some(server) = Server::of(dialect).filter(|_| authored.diagnostics.is_empty()) else {
        return authored;
    };
    let script = (analysed.blocks.as_ref()).map_or(written, |blocks| blocks.script);
    let mut program = FileProgram::new(&analysed.nodes, &analysed.semantic.model);
    let known = &mut Declarations::default();
    let analysed_script = analysed.semantic.script.unwrap_or(script);
    if !known.any_parts(
        &analysed.nodes,
        &analysed.nodes.get(analysed_script).definitions,
    ) {
        return authored;
    }
    for artifact in &mut authored.artifacts {
        let changed = statement(
            analysed,
            &mut program,
            known,
            [written, script],
            dialect,
            check_mode,
            server,
            artifact,
        );
        if let Some(sql) = changed {
            *artifact = Arc::new(SqlArtifact {
                sql,
                ..SqlArtifact::clone(artifact)
            });
        }
    }
    authored
}

fn statement(
    analysed: &Analysed,
    program: &mut FileProgram<'_>,
    known: &mut Declarations,
    [written, script]: [Id<Script>; 2],
    dialect: &str,
    check_mode: Option<CheckMode>,
    server: Server,
    artifact: &SqlArtifact,
) -> Option<String> {
    let nodes = &analysed.nodes;
    let root = program.relation(&artifact.name)?;
    let added = needed_rows(nodes, program, &root, known, server);
    let once = read_once(nodes, program, &root, known, server);
    if added.is_empty() && once.is_empty() {
        return None;
    }
    // Only what the statement reads is compiled again.
    let read = read_relations(nodes, program, &root, known)?;
    let names: BTreeSet<&str> = read.iter().map(|item| name(nodes, item)).collect();
    let written = |once: &[Once<Relation>]| {
        let changed = changed(nodes, program, &root, script, &names, &added, once)?;
        let stands = |ast: &Ast, model: &SemanticModel| {
            let mut after = FileProgram::new(ast, model);
            let found = after.relation(&artifact.name);
            found.is_some_and(|found| {
                added.iter().all(|item| {
                    let before = (nodes, &mut *program, &root);
                    check_changed(before, (ast, &mut after, &found), item, once)
                })
            })
        };
        compiled(
            analysed, changed, stands, written, dialect, check_mode, &names, artifact,
        )
    };
    first_written(&once, !added.is_empty(), written)
}

/// The nodes and the script of the relations `names` with the conditions `added`, where each
/// relation of `once` is read once below `root`, and the groups that PostgreSQL stores.
fn changed(
    nodes: &Ast,
    program: &mut FileProgram<'_>,
    root: &Relation,
    script: Id<Script>,
    names: &BTreeSet<&str>,
    added: &[Change<Relation>],
    once: &[Once<Relation>],
) -> Option<(Ast, Id<Script>, BTreeSet<String>)> {
    let mut ast = nodes.clone();
    let mut changed = ast.get(script).clone();
    changed.definitions.retain(|definition| match definition {
        Definition::TableDef(id) => names.contains(nodes.get(*id).name.as_str()),
        Definition::QueryDef(id) => names.contains(nodes.get(*id).name.as_str()),
        // A set that the statement does not read may name relations that are left out.
        Definition::SourceDef(id) if is_set(nodes, *id) => {
            names.contains(nodes.get(*id).name.as_str())
        }
        _ => true,
    });
    let mut script = ast.push(changed);
    let mut stored = BTreeSet::new();
    for item in added {
        let at = At::new(name(nodes, item.relation()?), None);
        let after = with_added(&mut ast, script, &at, item, true)?;
        let adds = only_adds(&ast, script, after, &at, item);
        debug_assert!(adds, "the edit changes more than a condition");
        if !adds {
            return None;
        }
        script = after;
        if let Change::Keys(added) = item
            && matches!(added.form, Form::Partner { .. })
        {
            let mut names = added
                .chain
                .iter()
                .rev()
                .filter_map(|item| grouped(nodes, item));
            stored.extend(names.next().map(str::to_owned));
        }
    }
    for item in once {
        let sound = check_read_once(nodes, program, root, item);
        debug_assert!(sound, "a relation that is read once fails its check");
        let reader = At::new(sound.then(|| name(nodes, &item.reader))?, None);
        let relation = At::new(name(nodes, &item.relation), None);
        let (before, places) = ([script; 2], [&reader, &relation]);
        let after = with_one_read(&mut ast, before, places, item, true)?;
        let same = only_reads_once(&mut ast, [before, after], places, item);
        debug_assert!(same, "the edit changes more than one read");
        if !same {
            return None;
        }
        script = after[1];
    }
    Some((ast, script, stored))
}

/// The SQL of the changed statement, where it has the columns of the authored one, relies on nothing
/// new, and each change `stands` where it belongs.
fn compiled(
    analysed: &Analysed,
    (mut ast, script, stored): (Ast, Id<Script>, BTreeSet<String>),
    stands: impl FnOnce(&Ast, &SemanticModel) -> bool,
    written: Id<Script>,
    dialect: &str,
    check_mode: Option<CheckMode>,
    names: &BTreeSet<&str>,
    artifact: &SqlArtifact,
) -> Option<String> {
    let model = &analysed.semantic.model;
    let semantic =
        pietto_semantic::semantic::analyzer::analyze_changed(&mut ast, script, check_mode);
    let read_apart = !semantic.model.model_reads.apart.is_empty();
    if read_apart
        || super::_has_errors(&semantic.diagnostics)
        || !same(model, &semantic.model, names, artifact)
    {
        return None;
    }
    let stands = stands(&ast, &semantic.model);
    debug_assert!(stands, "a condition does not stand where it was added");
    if !stands {
        return None;
    }
    let ir = pietto_ir::ir::builder::build_ir(&ast, semantic.script?, &semantic.model).ok()?;
    let mut file = analysed
        .blocks
        .as_ref()
        .map(super::file_ir)
        .unwrap_or_default();
    file.stored = stored;
    let blocks: Option<&FileRelations> = analysed.blocks.as_ref();
    let result = emitted_file(
        dialect,
        ir.ir.as_ref()?,
        &file,
        blocks,
        &ast,
        written,
        None,
        &semantic.model,
    );
    let sql = result
        .artifacts
        .iter()
        .find(|found| found.name == artifact.name)?;
    result.diagnostics.is_empty().then(|| sql.sql.clone())
}

fn name<'a>(ast: &'a Ast, relation: &Relation) -> &'a str {
    match relation {
        Relation::SourceDef(id) => &ast.get(*id).name,
        Relation::TableDef(id) => &ast.get(*id).name,
        Relation::QueryDef(id) => &ast.get(*id).name,
    }
}

/// The name of a relation that groups.
fn grouped<'a>(ast: &'a Ast, relation: &Relation) -> Option<&'a str> {
    let groups = match relation {
        Relation::SourceDef(_) => None,
        Relation::TableDef(id) => ast.get(*id).group_by_clause,
        Relation::QueryDef(id) => ast.get(*id).group_by_clause,
    };
    groups.map(|_| name(ast, relation))
}

/// Whether the statement has the columns that it had, and relies on no other declared key. A column
/// that is never None may lose the reason why, as a `where` says less than the `on` of a JOIN: the
/// rows are the same, and the text of a file does not tell it.
fn same(
    before: &SemanticModel,
    after: &SemanticModel,
    read: &BTreeSet<&str>,
    artifact: &SqlArtifact,
) -> bool {
    let definition = |model: &SemanticModel, name: &str| {
        TableDefOrQueryDef::of(*model.relation_symbols.get(name)?)
    };
    let columns = |model: &SemanticModel| {
        let schema = model
            .relation_row_schemas
            .get(&definition(model, &artifact.name)?)?;
        let fields = schema.fields.iter();
        let fields = fields.map(|(name, field)| {
            let kind = &field.resolved_type;
            (name.clone(), kind.name.clone(), field.digits)
        });
        Some(fields.collect::<Vec<_>>())
    };
    let keys = |model: &SemanticModel| -> HashSet<SourceKey> {
        (read.iter().filter_map(|name| definition(model, name)))
            .filter_map(|definition| model.reliances.get(&definition))
            .flatten()
            .map(|reliance| reliance.subject)
            .collect()
    };
    columns(before).is_some_and(|columns_before| columns(after) == Some(columns_before))
        && keys(after).is_subset(&keys(before))
}
