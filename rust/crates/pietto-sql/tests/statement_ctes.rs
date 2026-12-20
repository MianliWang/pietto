//! The two checks that walk every CTE of a statement, against their simple forms on generated
//! files: `hidden_table_read`, which once rebuilt the names of the CTEs before each reader, and
//! `alias_cte_outputs`, which once copied the statement's names for each CTE. Both forms give
//! one answer; the simple ones take time cubic in the length of a chain of relations.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, ProjectionIR, RelationIR, ScriptIR};
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::semantic::source_connectors::FILE_VALUES;
use pietto_sql::sql::relations::{
    _exists_reads, _relation_dependencies, _statement_names, Relations, Sources, alias_cte_outputs,
    casefold, hidden_table_read, static_str,
};

/// The CTE and table of the first read, in reader order, of a table without a schema that the
/// last CTE of its spelling before the reader hides.
fn simple_hidden_table_read(
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    mysql: bool,
) -> Option<(String, String)> {
    let spelling = |name: &str| {
        if mysql {
            casefold(name)
        } else {
            name.to_owned()
        }
    };
    for (index, reader) in dependencies.iter().chain([relation]).enumerate() {
        let reads = std::iter::once(&reader.source.target)
            .chain(reader.inputs.iter().map(|item| &item.target))
            .map(|target| (target.clone(), None))
            .chain(
                _exists_reads(reader)
                    .iter()
                    .map(|item| (item.target.clone(), item.connector.clone())),
            )
            .collect::<Vec<_>>();
        for (target, connector) in reads {
            if dependencies.iter().any(|item| item.symbol == target) {
                continue;
            }
            let connector =
                connector.or_else(|| sources.get(&target).map(|source| source.connector.clone()));
            let name = match connector {
                None => relations[&target].name.clone(),
                Some(connector) if connector.name == FILE_VALUES => continue,
                Some(connector) => static_str(&connector.arguments[0]),
            };
            let hiding = dependencies[..index]
                .iter()
                .rev()
                .find(|item| spelling(&item.name) == spelling(&name));
            if let Some(cte) = hiding.filter(|_| !name.contains('.')) {
                return Some((cte.name.clone(), name));
            }
        }
    }
    None
}

/// Each CTE with an output without an alias, its aliases chosen against a copy of every name
/// of the statement.
fn simple_alias_cte_outputs(
    dependencies: &[Arc<RelationIR>],
    relation: &Arc<RelationIR>,
) -> Vec<Arc<RelationIR>> {
    let mut statement = dependencies.to_vec();
    statement.push(relation.clone());
    let names = _statement_names(&statement);
    dependencies
        .iter()
        .map(|dependency| {
            if dependency
                .projections
                .iter()
                .all(|item| item.name.is_some())
            {
                return dependency.clone();
            }
            let mut used: BTreeSet<String> = names.clone();
            let projections = dependency
                .projections
                .iter()
                .map(|item| {
                    if item.name.is_some() {
                        return item.clone();
                    }
                    let candidates = (1..).map(|n| format!("__pietto_column_{n}"));
                    Arc::new(ProjectionIR {
                        name: Some(generated_name(candidates, &mut used).expect("a free name")),
                        ..(**item).clone()
                    })
                })
                .collect();
            Arc::new(RelationIR {
                projections,
                ..(**dependency).clone()
            })
        })
        .collect()
}

/// A file of up to nine relations over two tables. A table's name is, or differs only in case
/// or by a schema from, a relation's; relations read earlier ones and the tables through FROM,
/// JOIN and `any`; some outputs have no alias and some take the name an alias would get.
fn generated_file(next: &mut impl FnMut(usize) -> usize) -> String {
    const NAMES: [&str; 9] = ["a", "b", "c", "d", "e", "A", "B", "C", "D"];
    let mut names = NAMES.to_vec();
    for position in (1..names.len()).rev() {
        names.swap(position, next(position + 1));
    }
    names.truncate(2 + next(8));
    let mut source = "shape U:\n    id: Int\n    v: Int\n".to_owned();
    for table in ["s0", "s1"] {
        let name = names[next(names.len())];
        let name = match next(4) {
            0 => name.to_uppercase(),
            1 => format!("main.{name}"),
            _ => name.to_owned(),
        };
        source += &format!("source {table}: U = postgres.table(\"{name}\")\n");
    }
    for (position, name) in names.iter().enumerate() {
        let read = |next: &mut dyn FnMut(usize) -> usize| match next(3) {
            0 => ["s0", "s1"][next(2)],
            _ if position == 0 => "s0",
            _ => names[next(position)],
        };
        let from = read(next);
        source += &format!("query {name}:\n    from {from}\n");
        let joins: Vec<&str> = (0..next(3)).map(|_| read(next)).collect();
        for (join, target) in joins.iter().enumerate() {
            source += &format!("    let j{join} = {target}\n");
        }
        for join in 0..joins.len() {
            source += &format!("    inner join j{join} on {from}.id == j{join}.id\n");
        }
        if next(4) == 0 {
            source += &format!("    where any(x.id == {from}.id for x in {})\n", read(next));
        }
        source += &format!("    select:\n        id = {from}.id\n        v = {from}.v\n");
        for _ in 0..next(3) {
            source += &match next(5) {
                0 => format!("        __pietto_column_{} = {from}.v\n", 1 + next(3)),
                1 => format!("        __PIETTO_COLUMN_{} = {from}.v\n", 1 + next(3)),
                _ => format!("        {from}.v + {}\n", next(9)),
            };
        }
    }
    source
}

#[test]
fn the_cte_checks_give_the_answers_of_their_simple_forms() {
    let mut state = 11_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) % below as u64) as usize
    };
    let (mut hidden, mut clear, mut aliased, mut skipped) = (0, 0, 0, 0);
    let mut files = 0;
    while files < 300 {
        let source = generated_file(&mut next);
        // Two outputs of one name, or an alias that is taken twice: `check` refuses the file.
        let Some(script) = compiled(&source) else {
            continue;
        };
        files += 1;
        let mut sources: Sources = Sources::new();
        let mut relations: Relations = Relations::new();
        for definition in &script.definitions {
            match definition {
                DefinitionIR::SourceIR(item) => {
                    sources.insert(item.symbol.clone(), item.clone());
                }
                DefinitionIR::RelationIR(item) => {
                    relations.insert(item.symbol.clone(), item.clone());
                }
                _ => {}
            }
        }
        for relation in relations.values() {
            let dependencies = _relation_dependencies(relation, &relations).expect("no cycle");
            // Also in another order, without the last CTE and with the first one twice.
            let mut twice = dependencies.clone();
            twice.extend(dependencies.first().cloned());
            let orders = [
                dependencies.clone(),
                dependencies.iter().rev().cloned().collect(),
                dependencies[..dependencies.len().saturating_sub(1)].to_vec(),
                twice,
            ];
            for order in &orders {
                for mysql in [false, true] {
                    let found = hidden_table_read(relation, order, &sources, &relations, mysql);
                    let simple =
                        simple_hidden_table_read(relation, order, &sources, &relations, mysql);
                    assert_eq!(found, simple, "{order:?} {mysql}\n{source}");
                    match found {
                        Some(_) => hidden += 1,
                        None => clear += 1,
                    }
                }
                let found = alias_cte_outputs(order, relation).expect("aliases");
                let simple = simple_alias_cte_outputs(order, relation);
                assert_eq!(found, simple, "{source}");
                for ((found, simple), given) in found.iter().zip(&simple).zip(order) {
                    // A caller renders a CTE again only when it is not the relation it was.
                    assert_eq!(Arc::ptr_eq(found, given), Arc::ptr_eq(simple, given));
                    let fresh = (found.projections.iter().zip(&given.projections))
                        .filter(|(_, before)| before.name.is_none())
                        .map(|(after, _)| after.name.clone().expect("an alias"));
                    for (position, alias) in fresh.enumerate() {
                        aliased += 1;
                        // An alias past its place in the CTE avoided a name of the statement.
                        if alias != format!("__pietto_column_{}", position + 1) {
                            skipped += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(
        hidden > 1000 && clear > 5000 && aliased > 2500 && skipped > 1000,
        "{hidden} hidden, {clear} clear, {aliased} aliased, {skipped} skipped"
    );
}

/// The IR of `source`, or None when `check` refuses it.
fn compiled(source: &str) -> Option<ScriptIR> {
    let parsed = pietto_syntax::parser_api::parse_source(source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    if (semantic.diagnostics.iter())
        .any(|item| item.severity == pietto_diag::errors::Severity::Error)
    {
        return None;
    }
    let root = semantic.script.expect("a normalized script");
    let lowered = pietto_ir::ir::builder::build_ir(&nodes, root, &semantic.model).expect("IR");
    assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
    lowered.ir.as_deref().cloned()
}
