//! Column lineage (`pietto.lineage.v1`) over the corpora: every accepted single file of the
//! corpus AST dumps and every repository project that checks gets a document, never
//! `internal_lineage_incomplete` (the completeness law: each authored read placed once), and in
//! a single file every field read the IR resolves names the same source or relation field. In
//! either mode the field sets, which emission compares its plans with, are the leaves of the
//! document's values. Then the programs whose lineage was wrong, refused or unbounded.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::{Severity, StrOrPath};
use pietto_ir::ir::model::{DefinitionIR, ExpressionIR};
use pietto_metadata::_metadata::lineage::{
    Field, FieldSet, FieldSets, FileFacts, HopKind, Leaf, LineageBuilder, Place, Relation, Role,
    Row, Target, Transform, file_relations, member_fields,
};
use pietto_metadata::_metadata::lineage_document::{Body, Reader, lineage_json, lineage_text};
use pietto_metadata::_metadata::lineage_premises::PremiseFacts;
use pietto_project::_project_explain::lineage::{
    AuthoredLineage, ProjectLineage, build_project_lineage,
};
use pietto_project::_project_explain::relation_columns::checked_project;
use pietto_project_core::_project::file_relations::lower_file_relations;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;

#[allow(clippy::duplicate_mod)] // editor_oracle mounts it too
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

/// A field read's span and the relation and field it names.
type FieldRead = ((i64, i64, i64, i64), String, String);

/// The single file the CLI checks: lowered relation blocks, then analysis; the script it analyses
/// and what it found, but for a file with an error.
fn check_file(ast: &mut Ast, script: Id<Script>) -> Option<(Id<Script>, Arc<SemanticResult>)> {
    let lowered = lower_file_relations(ast, script).ok()?;
    let analysed = lowered.script;
    let semantic = pietto_semantic::semantic::analyzer::analyze(ast, analysed, None);
    let mut diagnostics = semantic.diagnostics.clone();
    lowered.semantic_diagnostics(&mut diagnostics);
    if diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error)
    {
        return None;
    }
    Some((analysed, semantic))
}

/// Every field reference of an IR expression with its span and owner.
fn field_refs(expression: &ExpressionIR, out: &mut Vec<FieldRead>) {
    if let ExpressionIR::FieldRefIR(field) = expression
        && let Some(id) = &field.field
        && let Some(owner) = &id.owner
    {
        let span = &field.span;
        out.push((
            (span.line, span.column, span.end_line, span.end_column),
            owner.name.clone(),
            id.name.clone(),
        ));
    }
    for inner in expression.nested_expressions() {
        field_refs(inner, out);
    }
}

/// The outputs of a single file's `built` whose values name other fields than its field sets.
fn file_field_set_failures(facts: &FileFacts<'_>, built: &[Arc<Relation>]) -> Vec<String> {
    let mut builder = LineageBuilder::field_sets(facts.ast, facts, FieldSets::default());
    let sets: Vec<Arc<Relation>> = file_relations(facts.ast, facts.script)
        .into_iter()
        .filter_map(|node| builder.relation(node, &Place::default()).ok())
        .collect();
    let numbers = builder.into_field_sets();
    field_set_failures(&sets, &|field| numbers.number(field), built)
}

/// The outputs of a project's `built` whose values name other fields than the sets that emission
/// compares its plans with, which it builds without the document.
fn project_field_set_failures(root: &Path, built: &[Arc<Relation>]) -> Vec<String> {
    let Ok((_, completed, parsed, _, _)) = checked_project(root, &[]) else {
        return vec!["the project does not check".to_owned()];
    };
    let Ok(lineage) = AuthoredLineage::new(&parsed, &completed) else {
        return vec!["no authored lineage".to_owned()];
    };
    let sets: Vec<Arc<Relation>> = (built.iter())
        .filter_map(|relation| {
            let module = relation.place.module.as_ref()?;
            lineage.relation(module, &relation.name).ok()
        })
        .collect();
    field_set_failures(&sets, &|field| lineage.number(field), built)
}

/// The outputs of `built` whose values name other fields than the field sets `sets` of the same
/// relations, whose fields `number` numbers.
fn field_set_failures(
    sets: &[Arc<Relation>],
    number: &dyn Fn(&Field) -> Option<usize>,
    built: &[Arc<Relation>],
) -> Vec<String> {
    let mut failures = Vec::new();
    if sets.len() != built.len() {
        failures.push("a relation without field sets".to_owned());
    }
    for (sets, relation) in sets.iter().zip(built) {
        // Neither a value nor a row for each read, but one set for each column.
        let mut rows = sets.outputs.iter().map(|output| output.rows.len());
        let mut values = sets.outputs.iter().flat_map(|output| &output.values);
        if !sets.reads.is_empty()
            || !sets.rows.is_empty()
            || rows.any(|rows| rows > 0)
            || values.any(|value| value.leaf.is_some())
        {
            failures.push(format!("{}: more than its field sets", relation.name));
        }
        let named: Vec<_> = (relation.outputs.iter())
            .map(|output| {
                let mut fields = FieldSet::default();
                for leaf in output.values.iter().filter_map(|value| value.leaf.as_ref()) {
                    let field = (
                        leaf.place.module.clone(),
                        leaf.source.clone(),
                        leaf.field.clone(),
                    );
                    fields.insert(number(&field).expect("a field that is read"));
                }
                (&output.name, fields)
            })
            .collect();
        let found: Vec<_> = (sets.outputs.iter())
            .map(|output| (&output.name, output.fields.clone()))
            .collect();
        if found != named {
            failures.push(format!("{}: other fields than its values", relation.name));
        }
    }
    failures
}

#[test]
fn every_accepted_corpus_file_has_complete_lineage() {
    let index = vectors::pack_files("../../../pietto-ast/tests/vectors/ast-dumps.pack.zst");
    let mut names: Vec<&String> = index
        .keys()
        .filter(|name| name.ends_with(".ast.json"))
        .collect();
    names.sort();
    let (mut files, mut relations, mut reads, mut compared) = (0, 0, 0, 0);
    let mut failures = Vec::new();
    for name in names {
        let Ok((mut ast, Some(root))) = decode_document(&vectors::ast_dump(name)) else {
            continue;
        };
        let Some(script) = ast.cast::<Script>(root) else {
            continue;
        };
        let Some((analysed, semantic)) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                check_file(&mut ast, script)
            }))
            .ok()
            .flatten()
        else {
            continue;
        };
        files += 1;
        let facts = FileFacts {
            ast: &ast,
            script,
            members: member_fields(&semantic.model.model_reads),
        };
        let premises = match PremiseFacts::of_file(&ast, script, &semantic.model) {
            Ok(premises) => premises,
            Err(incomplete) => {
                failures.push(format!("{name}: {}", incomplete.0));
                continue;
            }
        };
        let mut builder = LineageBuilder::new(&ast, &facts).premised(&premises);
        let mut built = Vec::new();
        for node in file_relations(&ast, script) {
            match builder.relation(node, &Place::default()) {
                Ok(relation) => built.push(relation),
                Err(incomplete) => failures.push(format!("{name}: {}", incomplete.0)),
            }
        }
        relations += built.len();
        let differing = file_field_set_failures(&facts, &built);
        failures.extend(differing.iter().map(|item| format!("{name}: {item}")));
        // The IR's resolution of each field read, where the IR builds.
        let ir = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pietto_ir::ir::builder::build_ir(
                &ast,
                semantic.script.unwrap_or(analysed),
                &semantic.model,
            )
        }));
        let mut resolved: HashMap<(i64, i64, i64, i64), (String, String)> = HashMap::new();
        if let Ok(Ok(result)) = ir
            && let Some(ir) = &result.ir
        {
            for definition in &ir.definitions {
                let DefinitionIR::RelationIR(relation) = definition else {
                    continue;
                };
                for (_, expressions) in relation.field_expressions() {
                    let mut found = Vec::new();
                    for expression in &expressions {
                        field_refs(expression, &mut found);
                    }
                    for (span, owner, field) in found {
                        resolved.insert(span, (owner, field));
                    }
                }
            }
        }
        for relation in &built {
            for read in &relation.reads {
                reads += 1;
                let location = &read.location;
                let span = (
                    location.line,
                    location.column,
                    location.end_line.unwrap_or_default(),
                    location.end_column.unwrap_or_default(),
                );
                let Some((owner, field)) = resolved.get(&span) else {
                    continue;
                };
                let named = match &read.target {
                    Target::Source(leaf) => Some((&leaf.source, &leaf.field)),
                    Target::Relation {
                        relation, output, ..
                    } => Some((relation, output)),
                    _ => None,
                };
                compared += 1;
                if let Some((relation, output)) = named
                    && (relation != owner || output != field)
                    && !owner.contains('$')
                {
                    failures.push(format!(
                        "{name}: read at {}:{} names {relation}.{output}, the IR {owner}.{field}",
                        location.line, location.column
                    ));
                }
            }
        }
    }
    println!(
        "{files} accepted files, {relations} relations, {reads} reads, {compared} compared with the IR"
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(files > 1000 && compared > 1000, "the corpus shrank");
}

fn project_roots(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name == "target" || name == ".git")
            {
                continue;
            }
            project_roots(&path, out);
        } else if path.file_name().is_some_and(|name| name == "pietto.toml")
            && let Some(parent) = path.parent()
        {
            out.push(parent.to_path_buf());
        }
    }
}

#[test]
fn every_repository_project_that_checks_has_complete_lineage() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut roots = Vec::new();
    for dir in ["examples", "docs", "tests", "rust/crates"] {
        project_roots(&repository.join(dir), &mut roots);
    }
    let (mut checked, mut relations) = (0, 0);
    let mut failures = Vec::new();
    for root in &roots {
        let Ok(result) =
            std::panic::catch_unwind(|| build_project_lineage(root, None, None, None, &[]))
        else {
            continue;
        };
        let errors: Vec<String> = result
            .document
            .cli_errors
            .iter()
            .map(|error| format!("{error:?}"))
            .collect();
        if errors
            .iter()
            .any(|error| error.contains("internal_lineage_incomplete"))
        {
            failures.push(format!("{}: {}", root.display(), errors.join("; ")));
            continue;
        }
        if result.exit_code != 0 {
            continue;
        }
        checked += 1;
        if let pietto_metadata::_metadata::lineage_document::Body::Relations(found) =
            &result.document.body
        {
            relations += found.len();
            let differing = project_field_set_failures(root, found);
            failures.extend(
                differing
                    .iter()
                    .map(|item| format!("{}: {item}", root.display())),
            );
        }
    }
    println!(
        "{} roots, {checked} checked projects, {relations} relations",
        roots.len()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(checked > 100, "the project corpus shrank");
}

/// The relations `explain --lineage` builds for a single file's `text`, if it checks.
fn checked_file_lineage(text: &str) -> Option<Result<Vec<Arc<Relation>>, String>> {
    let path = PyStr::from("main.pietto");
    let parsed = parse_source(text, Some(StrOrPath::Str(&path)));
    if parsed
        .diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error)
    {
        return None;
    }
    let mut ast = parsed.nodes;
    let script = parsed.ast?;
    let (_, semantic) = check_file(&mut ast, script)?;
    let facts = FileFacts {
        ast: &ast,
        script,
        members: member_fields(&semantic.model.model_reads),
    };
    let premises = match PremiseFacts::of_file(&ast, script, &semantic.model) {
        Ok(premises) => premises,
        Err(incomplete) => return Some(Err(incomplete.0)),
    };
    let mut builder = LineageBuilder::new(&ast, &facts).premised(&premises);
    Some(
        file_relations(&ast, script)
            .into_iter()
            .map(|node| {
                builder
                    .relation(node, &Place::default())
                    .map_err(|incomplete| incomplete.0)
            })
            .collect(),
    )
}

/// The relations `explain --lineage` builds for a single file's `text`.
fn file_lineage(text: &str) -> Vec<Arc<Relation>> {
    checked_file_lineage(text)
        .expect("the text checks")
        .unwrap_or_else(|incomplete| panic!("incomplete: {incomplete}"))
}

/// `explain --lineage --project` over `files` written as a schema 2 project `name`.
fn project_lineage(name: &str, files: &[(&str, &str)], uses: Option<&str>) -> ProjectLineage {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lineage-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a scratch directory");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    for (file, text) in files {
        std::fs::write(root.join(file), text).expect("a module");
    }
    let lineage = build_project_lineage(&root, None, uses, None, &[]);
    if let Body::Relations(built) = &lineage.document.body
        && lineage.exit_code == 0
    {
        let differing = project_field_set_failures(&root, built);
        assert!(differing.is_empty(), "{name}: {}", differing.join("\n"));
    }
    lineage
}

fn project_relations(name: &str, text: &str) -> Vec<Arc<Relation>> {
    let built = project_lineage(name, &[("main.pietto", text)], None);
    let errors: Vec<String> = built
        .document
        .cli_errors
        .iter()
        .map(|error| format!("{error:?}"))
        .collect();
    match built.document.body {
        Body::Relations(relations) if built.exit_code == 0 => relations,
        _ => panic!("project lineage failed ({}): {errors:?}", built.exit_code),
    }
}

fn project_readers(name: &str, text: &str, uses: &str) -> Vec<Reader> {
    match project_lineage(name, &[("main.pietto", text)], Some(uses))
        .document
        .body
    {
        Body::Uses(_, readers) => readers,
        _ => panic!("no readers"),
    }
}

fn relation<'r>(relations: &'r [Arc<Relation>], name: &str) -> &'r Relation {
    relations
        .iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| panic!("no relation {name}"))
}

/// The text form and the read targets, without places: equal in a file and in a project.
fn summary(relations: &[Arc<Relation>]) -> String {
    let mut out: Vec<String> = lineage_text(relations, None, &HashMap::new())
        .iter()
        .map(|line| line.trim_start_matches("main.pietto ").to_owned())
        .collect();
    for relation in relations {
        for read in &relation.reads {
            out.push(match &read.target {
                Target::Source(leaf) => format!("read {}.{}", leaf.source, leaf.field),
                Target::Relation {
                    relation, output, ..
                } => format!("read {relation}.{output}"),
                Target::Let(name) => format!("read let {name}"),
                Target::Parameter(name) => format!("read parameter {name}"),
                Target::Unknown(reason) => format!("read unknown {reason}"),
            });
        }
    }
    out.join("\n")
}

#[test]
fn every_repository_file_has_its_lineage_as_a_project() {
    // The same text as the one module of a project: the same lineage, relation by relation.
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    for dir in ["examples", "tests/fixtures", "rust/crates"] {
        let mut pending = vec![repository.join(dir)];
        while let Some(path) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            if path.join("pietto.toml").exists() {
                continue;
            }
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && !path.ends_with("target") {
                    pending.push(path);
                } else if path
                    .extension()
                    .is_some_and(|extension| extension == "pietto")
                {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    let (mut compared, mut failures) = (0, Vec::new());
    for (position, path) in files.iter().enumerate() {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let file = match checked_file_lineage(&text) {
            None => continue,
            Some(Err(incomplete)) => {
                failures.push(format!("{}: file: {incomplete}", path.display()));
                continue;
            }
            Some(Ok(relations)) => relations,
        };
        let project = project_lineage(&format!("file{position}"), &[("main.pietto", &text)], None);
        let relations = match project.document.body {
            Body::Relations(relations) if project.exit_code == 0 => relations,
            _ if !project.refusals.is_empty() => {
                failures.push(format!(
                    "{}: project: {:?}",
                    path.display(),
                    project.refusals
                ));
                continue;
            }
            _ => continue,
        };
        compared += 1;
        let by_name = |relations: &[Arc<Relation>]| -> Vec<(String, String)> {
            let mut found: Vec<(String, String)> = relations
                .iter()
                .map(|item| (item.name.clone(), summary(std::slice::from_ref(item))))
                .collect();
            found.sort();
            found
        };
        if by_name(&file) != by_name(&relations) {
            failures.push(format!(
                "{}: file and project lineage differ",
                path.display()
            ));
        }
    }
    println!("{} files, {compared} compared", files.len());
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(compared > 50, "the file corpus shrank");
}

/// `(transform, function, leaf, hops)` of one value.
type Summary = (String, Option<String>, Option<String>, Vec<String>);

/// `(transform, function, leaf, hops)` of an output's values.
fn values(relation: &Relation, output: &str) -> Vec<Summary> {
    let output = relation
        .outputs
        .iter()
        .find(|item| item.name.as_deref() == Some(output))
        .unwrap_or_else(|| panic!("no output {output}"));
    output
        .values
        .iter()
        .map(|value| {
            (
                value.transform.value().to_owned(),
                value.function.clone(),
                value
                    .leaf
                    .as_ref()
                    .map(|leaf| format!("{}.{}", leaf.source, leaf.field)),
                value
                    .hops
                    .iter()
                    .map(|hop| format!("{} {}", hop.kind.value(), hop.name))
                    .collect(),
            )
        })
        .collect()
}

const ORDERS: &str = "shape Order:\n    id: Int\n    customer_id: Int\n    amount: Int\n    order_key = unique(id)\n    customer_id_key = unique(customer_id)\nshape Customer:\n    id: Int\n    region: Text\n    customer_key = unique(id)\n\n\
source orders: Order = postgres.table(\"orders\")\n\nsource customers: Customer = postgres.table(\"customers\")\n";

#[test]
fn grouping_lists_have_the_same_bytes_in_a_fixed_buffer_and_a_vector() {
    let text = format!(
        "{ORDERS}\nquery grouped:\n    from orders\n    group by rollup(customer_id)\n    select n = count()\n"
    );
    let result = project_lineage("grouped-json", &[("main.pietto", &text)], None);
    assert!(result.document.ok());
    let json = lineage_json(&result.document).expect("encode lineage");
    let mut buffer = vec![0u8; json.byte_len().expect("size")];
    let error = json.write_to(&mut buffer[1..]).expect_err("short buffer");
    assert_eq!(error.kind(), std::io::ErrorKind::WriteZero);
    json.write_to(buffer.as_mut_slice()).expect("exact buffer");
    assert_eq!(buffer, json.into_bytes().expect("vector"));
    assert!(String::from_utf8(buffer).expect("ASCII JSON").contains(
        r#""grouping_sets":{"groups":[["customer_id"]],"key":"customer_id","totals":[[]]}"#
    ));
}

/// A chain of `tables` tables, each `f = f + h` and `h = h + f` over the one before, and each
/// filtered by its input's two columns: 2^n paths to each leaf, n filters upstream of the last.
fn chain(tables: usize) -> String {
    let mut text =
        String::from("shape T:\n    f: Int\n    h: Int\nsource t0: T = postgres.table(\"t0\")\n");
    for table in 1..=tables {
        text.push_str(&format!(
            "table t{table}:\n    from t{}\n    where f > h\n    select:\n        f = f + h\n        h = h + f\n",
            table - 1
        ));
    }
    text
}

/// A chain of `levels` set operations over a source, each the `union all` of the one before
/// twice: 2^n paths to each leaf.
fn union_chain(levels: usize) -> String {
    let mut text = String::from(
        "shape Pair:\n    id: Int\n    key: Int\nsource rhs: Pair = postgres.table(\"rhs\")\n\
         query u0:\n    union all:\n        from rhs\n        from rhs\n",
    );
    for level in 1..=levels {
        text.push_str(&format!(
            "query u{level}:\n    union all:\n        from u{0}\n        from u{0}\n",
            level - 1
        ));
    }
    text
}

#[test]
fn lineage_grows_with_the_program_not_with_its_paths() {
    // A set operation's column: one value per operand, leaf and transform, at the operand in
    // its own text; one row per role, leaf and operand.
    let relations = project_relations("unions", &union_chain(8));
    for relation in &relations {
        assert!(
            relation.rows.len() <= 4,
            "{}: {} rows",
            relation.name,
            relation.rows.len()
        );
        for output in &relation.outputs {
            assert!(
                output.values.len() <= 2,
                "{}: {}",
                relation.name,
                output.values.len()
            );
        }
    }
    let last = relation(&relations, "u8");
    let id: Vec<(i64, Option<String>, Vec<String>)> = last.outputs[0]
        .values
        .iter()
        .map(|value| {
            (
                value.location.line,
                value
                    .leaf
                    .as_ref()
                    .map(|leaf| format!("{}.{}", leaf.source, leaf.field)),
                value
                    .hops
                    .iter()
                    .map(|hop| format!("{} {}", hop.kind.value(), hop.name))
                    .collect(),
            )
        })
        .collect();
    // u8's operands are its lines 39 and 40.
    let operand = |line| {
        (
            line,
            Some("rhs.id".to_owned()),
            vec!["upstream u7".to_owned()],
        )
    };
    assert_eq!(id, [operand(39), operand(40)]);
    // One value per read, leaf and transform, whose hops stop at the relation it reads; one
    // row per role and leaf that an input carries in, at the clause that introduces it.
    let text = chain(14);
    for (mode, relations) in [
        ("file", file_lineage(&text)),
        ("project", project_relations("chain", &text)),
    ] {
        for relation in &relations {
            for output in &relation.outputs {
                assert!(
                    output.values.len() <= 4,
                    "{mode} {}: {:?}",
                    relation.name,
                    output.values.len()
                );
                assert!(
                    output.values.iter().all(|value| value.hops.len() <= 1),
                    "{mode} {}",
                    relation.name
                );
            }
            assert!(
                relation.rows.len() <= 6,
                "{mode} {}: {} rows",
                relation.name,
                relation.rows.len()
            );
        }
        let last = relation(&relations, "t14");
        assert_eq!(
            values(last, "f")
                .iter()
                .map(|(_, _, leaf, hops)| (leaf.clone(), hops.clone()))
                .collect::<Vec<_>>(),
            // `f` reaches t0.f then t0.h, `h` t0.h then t0.f: each read once per leaf.
            [
                (Some("t0.f".to_owned()), vec!["upstream t13".to_owned()]),
                (Some("t0.h".to_owned()), vec!["upstream t13".to_owned()]),
                (Some("t0.h".to_owned()), vec!["upstream t13".to_owned()]),
                (Some("t0.f".to_owned()), vec!["upstream t13".to_owned()]),
            ],
            "{mode}"
        );
    }
}

/// Follows each value of `output` of `name` that reaches `leaf` (any, at the start) through each
/// hop into a table or query to the output it names, whose own values continue the path: every
/// `(relation, output, leaf field)` passed, and the relations where a path ends at its leaf.
fn follow(
    relations: &[Arc<Relation>],
    (name, output): (&str, &str),
    leaf: Option<&Leaf>,
    seen: &mut BTreeSet<(String, String, String)>,
    ends: &mut BTreeSet<String>,
) {
    if let Some(leaf) = leaf
        && !seen.insert((name.to_owned(), output.to_owned(), leaf.field.clone()))
    {
        return;
    }
    let found = relation(relations, name);
    let item = found
        .outputs
        .iter()
        .find(|item| item.name.as_deref() == Some(output))
        .unwrap_or_else(|| panic!("no output {output} of {name}"));
    for value in &item.values {
        let Some(reached) = value.leaf.as_deref() else {
            continue;
        };
        if leaf.is_some_and(|leaf| leaf != reached) {
            continue;
        }
        seen.insert((name.to_owned(), output.to_owned(), reached.field.clone()));
        let entered: Vec<_> = value
            .hops
            .iter()
            .filter(|hop| hop.kind == HopKind::Upstream)
            .collect();
        if entered.is_empty() {
            ends.insert(name.to_owned());
        }
        for hop in entered {
            let Some(next) = hop.output.as_deref() else {
                panic!(
                    "the hop of {name}.{output} into {} names no output",
                    hop.name
                );
            };
            follow(relations, (&hop.name, next), Some(reached), seen, ends);
        }
    }
}

#[test]
fn every_hop_is_reachable_through_the_output_it_names() {
    // A chain of 16 tables over t0, t8 renaming f to g: each value of t16.f is followed, hop
    // by hop, through the output each hop into a table names, the renamed one by its name there,
    // to t1, which reads t0.
    let mut text = String::from(
        "shape T:\n    f: Int\n    h: Int\nsource t0: T = postgres.table(\"t0\")\n\
         table t1:\n    from t0\n    select:\n        f\n        h\n",
    );
    for table in 2..=16 {
        let columns = match table {
            8 => "g = f\n        h".to_owned(),
            9 => "f = g + h\n        h = h + g".to_owned(),
            _ => "f = f + h\n        h = h + f".to_owned(),
        };
        text.push_str(&format!(
            "table t{table}:\n    from t{}\n    select:\n        {columns}\n",
            table - 1
        ));
    }
    // Each table's two outputs reach both fields of t0, t16's one followed; t1 reads one each.
    let mut expected = BTreeSet::from([
        ("t1".to_owned(), "f".to_owned(), "f".to_owned()),
        ("t1".to_owned(), "h".to_owned(), "h".to_owned()),
    ]);
    for table in 2..=16 {
        let outputs: &[&str] = match table {
            16 => &["f"],
            8 => &["g", "h"],
            _ => &["f", "h"],
        };
        for output in outputs {
            for field in ["f", "h"] {
                expected.insert((format!("t{table}"), (*output).to_owned(), field.to_owned()));
            }
        }
    }
    for (mode, relations) in [
        ("file", file_lineage(&text)),
        ("project", project_relations("chain16", &text)),
    ] {
        let (mut seen, mut ends) = (BTreeSet::new(), BTreeSet::new());
        follow(&relations, ("t16", "f"), None, &mut seen, &mut ends);
        assert_eq!(seen, expected, "{mode}");
        assert_eq!(ends, BTreeSet::from(["t1".to_owned()]), "{mode}");
        // The hop of g's value names t7's f; t9's hops name t8's g.
        let named = |name: &str, output: &str| -> BTreeSet<Option<String>> {
            relation(&relations, name)
                .outputs
                .iter()
                .filter(|item| item.name.as_deref() == Some(output))
                .flat_map(|item| &item.values)
                .flat_map(|value| &value.hops)
                .map(|hop| hop.output.clone())
                .collect()
        };
        assert_eq!(named("t8", "g"), BTreeSet::from([Some("f".to_owned())]));
        assert_eq!(
            named("t9", "f"),
            BTreeSet::from([Some("g".to_owned()), Some("h".to_owned())])
        );
    }
    // The JSON form writes it on each hop (keys sorted: `name`, then `output`).
    let json =
        lineage_json(&project_lineage("chain16-json", &[("main.pietto", &text)], None).document)
            .expect("encode lineage")
            .into_bytes()
            .expect("lineage bytes");
    let json = String::from_utf8(json).expect("ASCII JSON");
    assert!(json.contains("\"name\":\"t8\",\"output\":\"g\""));
    // A let's path goes on in the same list: a relation let's hop names no output.
    let text = format!(
        "{ORDERS}\nquery q:\n    let big:\n        from orders\n        where amount > 10\n        select:\n            id\n    from big\n    select:\n        id\n"
    );
    for relations in [file_lineage(&text), project_relations("let-hop", &text)] {
        let hops: Vec<(HopKind, Option<String>)> = relation(&relations, "q").outputs[0]
            .values
            .iter()
            .flat_map(|value| &value.hops)
            .map(|hop| (hop.kind, hop.output.clone()))
            .collect();
        assert_eq!(hops, [(HopKind::RelationLet, None)]);
    }
    // A set operand's hop passes no read: it names the operand's output, and an operand whose
    // two outputs read one leaf brings one set_branch row with both hops.
    let text = format!(
        "{}table pair:\n    from rhs\n    select:\n        id\n        key = id\n\
         query both:\n    union all:\n        from pair\n        from pair\n",
        union_chain(4)
    );
    let relations = project_relations("unions-follow", &text);
    let (mut seen, mut ends) = (BTreeSet::new(), BTreeSet::new());
    follow(&relations, ("u4", "id"), None, &mut seen, &mut ends);
    assert_eq!(seen.len(), 5);
    assert_eq!(ends, BTreeSet::from(["u0".to_owned()]));
    let named = |rows: &[Row]| -> Vec<(String, Vec<Option<String>>)> {
        rows.iter()
            .map(|row| {
                (
                    format!("{} {}", row.role.value(), row.leaf.field),
                    row.hops.iter().map(|hop| hop.output.clone()).collect(),
                )
            })
            .collect()
    };
    let operand = || {
        (
            "set_branch id".to_owned(),
            vec![Some("id".to_owned()), Some("key".to_owned())],
        )
    };
    assert_eq!(
        named(&relation(&relations, "both").rows),
        [operand(), operand()]
    );
    // A row that an output of the entered relation holds itself, here the window order of `s`,
    // goes on at that output: its hop names `s`, for w's own rows hold no such row.
    let text = format!(
        "{ORDERS}\nquery w:\n    from orders\n    select:\n        id\n        s = sum(amount) window(order by id)\n\
query u:\n    union all:\n        from w\n        from w\n\
query down:\n    from w\n    where s > 1\n    select:\n        id\n"
    );
    let relations = project_relations("rows-follow", &text);
    let w = relation(&relations, "w");
    assert_eq!(named(&w.rows), []);
    assert_eq!(
        named(&w.outputs[1].rows),
        [("window_order id".to_owned(), vec![])]
    );
    let through_s = |row: &str| (row.to_owned(), vec![Some("s".to_owned())]);
    assert_eq!(
        named(&relation(&relations, "u").outputs[1].rows),
        [through_s("window_order id"), through_s("window_order id")]
    );
    assert_eq!(
        named(&relation(&relations, "down").rows),
        [through_s("filter amount"), through_s("filter id")]
    );
}

#[test]
fn the_text_form_writes_hops_that_differ_only_in_their_output_once() {
    // An operand's two outputs over one leaf are two hops of its set_branch row and one in the
    // text, which names no output; two reads of `pair` stay two.
    let text = format!(
        "{ORDERS}\ntable pair:\n    from orders\n    select:\n        id\n        key = id\n\
query both:\n    union all:\n        from pair\n        from pair\n\
query twice:\n    let x:\n        from pair\n        select:\n            s = id + key\n    from x\n    select:\n        s\n"
    );
    let relations = project_relations("text-once", &text);
    assert_eq!(relation(&relations, "both").rows[0].hops.len(), 2);
    let text = summary(&relations);
    for line in [
        "  rows: set_branch: orders.id via upstream pair; set_branch: orders.id via upstream pair",
        "  s <- computed: orders.id via relation_let x, upstream pair, upstream pair",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}\n{text}");
    }
}

/// EXCEPT keeps rows of its first operand: a column of another operand is no value, and what
/// decides that operand's values decides rows.
#[test]
fn an_except_column_reads_the_first_operand_alone() {
    let text = format!(
        "{ORDERS}\nquery ranked:\n    from orders\n    select:\n        id = row_number() window(order by amount)\n\nquery left_over:\n    except all:\n        from customer_ids\n        from ranked\n        from orders_ids\n\nquery customer_ids:\n    from customers\n    select:\n        id\n\nquery orders_ids:\n    from orders\n    select:\n        id = customer_id\n"
    );
    let relations = project_relations("except", &text);
    let left = relation(&relations, "left_over");
    assert_eq!(
        values(left, "id"),
        [(
            "identity".to_owned(),
            None,
            Some("customers.id".to_owned()),
            vec!["upstream customer_ids".to_owned()]
        )]
    );
    assert!(left.outputs[0].rows.is_empty());
    let rows: Vec<String> = (left.rows.iter())
        .map(|row| {
            format!(
                "{} {}.{}",
                row.role.value(),
                row.leaf.source,
                row.leaf.field
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            "set_branch customers.id",
            "window_order orders.amount",
            "set_branch orders.customer_id"
        ]
    );
}

/// Emission builds the source fields of each column without the document: `project_relations`
/// compares the two, here for each operand of a set and for what a let captures and collects.
#[test]
fn each_operand_and_each_collected_column_is_in_the_document() {
    let text = format!(
        "{ORDERS}\nquery a1:\n    from orders\n    select:\n        k = id\n\nquery a2:\n    from customers\n    select:\n        k = id\n\nquery a3:\n    from orders\n    select:\n        k = customer_id\n\nquery three:\n    union all:\n        from a1\n        from a2\n        from a3\n\nquery gathered:\n    let recent:\n        capture customers\n        from orders\n        where customer_id == customers.id\n        select:\n            id\n            amount\n        order by id\n    from customers\n    select:\n        id\n        items = collect recent\n"
    );
    let relations = project_relations("operands", &text);
    let leaves = |name: &str, output: &str| -> Vec<String> {
        (values(relation(&relations, name), output).into_iter())
            .filter_map(|(_, _, leaf, _)| leaf)
            .collect()
    };
    assert_eq!(
        leaves("three", "k"),
        ["orders.id", "customers.id", "orders.customer_id"]
    );
    assert_eq!(leaves("gathered", "items"), ["orders.id", "orders.amount"]);
}

/// An operation on a collected list reads the list, whichever of its fields it names.
#[test]
fn a_list_operation_reads_the_whole_list() {
    let text = format!(
        "{ORDERS}\nquery parent:\n    let recent:\n        from orders\n        select:\n            id\n            amount\n        order by customer_id\n    from customers\n    select:\n        id\n        nested = collect recent\n\nquery result:\n    from parent\n    select:\n        n = len(parent.nested)\n        total = sum(o.amount for o in parent.nested if o.id > 1)\n        found = any(o.amount > 1 for o in parent.nested)\n"
    );
    let relations = project_relations("lists", &text);
    let result = relation(&relations, "result");
    for output in &result.outputs {
        let leaves: Vec<&str> = (output.values.iter())
            .filter_map(|value| value.leaf.as_deref())
            .map(|leaf| leaf.field.as_str())
            .collect();
        assert_eq!(leaves, ["id", "amount"], "{:?}", output.name);
        let [order] = output.rows.as_slice() else {
            panic!("{:?}", output.name)
        };
        assert_eq!(
            (order.role, order.leaf.field.as_str()),
            (Role::Order, "customer_id")
        );
    }
}

#[test]
fn a_relation_named_group_is_tested_as_a_relation() {
    let text = format!(
        "{ORDERS}\nquery buyers:\n    let group = orders\n    from customers\n    where any(o.customer_id == customers.id for o in group)\n    select:\n        id\n"
    );
    let relations = file_lineage(&text);
    let buyers = relation(&relations, "buyers");
    let reads: Vec<String> = buyers
        .reads
        .iter()
        .map(|read| match &read.target {
            Target::Source(leaf) => format!("{}.{}", leaf.source, leaf.field),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        reads,
        ["orders.customer_id", "customers.id", "customers.id"]
    );
    assert!(buyers.rows.iter().all(|row| row.role.value() == "exists"));
    assert_eq!(
        summary(&relations),
        summary(&project_relations("group", &text))
    );
}

#[test]
fn a_def_takes_a_call_whose_arguments_name_no_row() {
    // ORDER BY binds no relationship call: `Key(rows)` is the def, over the field rows.rows.
    let text = "shape Row:\n    rows: Int\n    other: Int\nsource rows: Row = postgres.table(\"rows\")\n\
def Key(x: Int) -> Int: return x\nrelationship Key(row: Row):\n    row.other > 0\n\
query q:\n    from rows\n    select:\n        rows\n    order by:\n        Key(rows)\n\
query r:\n    from rows\n    select:\n        ok = Key(other)\n";
    for relations in [file_lineage(text), project_relations("defrel", text)] {
        let q = relation(&relations, "q");
        let reads: Vec<(i64, i64)> = q
            .reads
            .iter()
            .map(|read| (read.location.line, read.location.column))
            .collect();
        assert_eq!(reads, [(11, 9), (13, 13)]);
        let rows: Vec<(&str, &str)> = q
            .rows
            .iter()
            .map(|row| (row.role.value(), row.leaf.field.as_str()))
            .collect();
        assert_eq!(rows, [("order", "rows")]);
        assert_eq!(
            values(relation(&relations, "r"), "ok")[0].2.as_deref(),
            Some("rows.other")
        );
    }
}

#[test]
fn a_def_and_a_relationship_of_one_name_bind_where_the_check_binds_them() {
    // A call that names an `any` binder's row is the relationship in every clause, a WHERE
    // before a JOIN and a value let included; a single file's value let binds an input's row
    // too (its check moves the let into the `let:` block first), a project module's does not.
    let head = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nshape More:\n    id: Int\n    other: Int\n    o: Int\n\
source rows: Row = postgres.table(\"rows\")\nsource more: More = postgres.table(\"more\")\n\
def Key(x: Int) -> Bool: return x > 1\nrelationship Key(row: More):\n    row.other > 0\n";
    let joined = format!(
        "{head}relationship Same(a: Row, b: More):\n    a.id == b.id\n\
query q:\n    from rows\n    where any(Key(o) for o in more)\n    inner join more on Same(rows, more)\n    select:\n        id = rows.id\n"
    );
    let named = format!(
        "{head}query q:\n    from rows\n    let p = any(Key(o) for o in more)\n    where p\n    select:\n        id\n"
    );
    // The WHERE before a JOIN binds the FROM row too.
    let from = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nshape More:\n    id: Int\n    other: Int\n\
source rows: Row = postgres.table(\"rows\")\nsource more: More = postgres.table(\"more\")\n\
def Active(x: Int) -> Bool: return x > 1\nrelationship Active(row: Row):\n    row.other > 0\n\
relationship Same(a: Row, b: More):\n    a.id == b.id\n\
query q:\n    from rows\n    where any(Active(rows) and o.id == rows.id for o in more)\n    inner join more on Same(rows, more)\n    select:\n        id = rows.id\n".to_owned();
    for (name, text, expected) in [
        ("joined", &joined, &["more.other"][..]),
        ("named", &named, &["more.other"][..]),
        ("from", &from, &["rows.other", "more.id", "rows.id"][..]),
    ] {
        for relations in [file_lineage(text), project_relations(name, text)] {
            let q = relation(&relations, "q");
            // The relationship's body reads more.other; no read is of the field more.o.
            let tested: Vec<String> = q
                .rows
                .iter()
                .filter(|row| row.role == Role::Exists)
                .map(|row| format!("{}.{}", row.leaf.source, row.leaf.field))
                .collect();
            assert_eq!(tested, expected, "{name}");
            assert!(
                q.reads
                    .iter()
                    .all(|read| !matches!(&read.target, Target::Source(leaf) if leaf.field == "o")),
                "{name}"
            );
        }
    }
    let input = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nsource rows: Row = postgres.table(\"rows\")\n\
def Key(x: Int) -> Int: return x + 1\nrelationship Key(row: Row):\n    row.other > 0\n\
query q:\n    from rows\n    let p = Key(rows)\n    where p\n    select:\n        id\n";
    let rows: Vec<String> = relation(&file_lineage(input), "q")
        .rows
        .iter()
        .map(|row| {
            format!(
                "{} {}.{}",
                row.role.value(),
                row.leaf.source,
                row.leaf.field
            )
        })
        .collect();
    assert_eq!(rows, ["filter rows.other"]);
    // A project module's check reads `Key(rows)` as the def, of a field it refuses.
    assert_eq!(
        project_lineage("input", &[("main.pietto", input)], None).exit_code,
        1
    );
    // A captured row is no row of the call: the def reads the let's field orders.rows.
    let captured = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nshape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\n    rows: Int\n    order_key = unique(id)\n\
source rows: Row = postgres.table(\"rows\")\nsource orders: Order = postgres.table(\"orders\")\n\
def Key(x: Int) -> Bool: return x > 1\nrelationship Key(row: Row):\n    row.other > 0\n\
query parent:\n    let recent:\n        capture rows\n        from orders\n        where Key(rows)\n        select:\n            total\n        order by id\n    from rows\n    select:\n        id\n        totals = collect recent\n";
    let parent = project_relations("captured", captured);
    let filters: Vec<String> = relation(&parent, "parent").outputs[1]
        .rows
        .iter()
        .filter(|row| row.role == Role::Filter)
        .map(|row| format!("{}.{}", row.leaf.source, row.leaf.field))
        .collect();
    assert_eq!(filters, ["orders.rows"]);
    // A project module's table or query with relation lets: its check inlines every def call
    // before it lowers the block, in the body and in its lets; a file lowers the block first.
    let block = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nshape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\n    rows: Int\n\
source rows: Row = postgres.table(\"rows\")\nsource orders: Order = postgres.table(\"orders\")\n\
def Key(x: Int) -> Bool: return x > 1\nrelationship Key(row: Row):\n    row.other > 0\nquery q:\n";
    let body = format!(
        "{block}    let few:\n        from orders\n        select:\n            id\n            rows\n    from rows\n    inner join few on few.id == rows.id\n    where Key(rows)\n    select:\n        id = rows.id\n"
    );
    let let_body = format!(
        "{block}    let few:\n        from rows\n        inner join orders on orders.id == rows.id\n        where Key(rows)\n        select:\n            id = rows.id\n    from few\n    select:\n        id\n"
    );
    let filters = |relations: &[Arc<Relation>]| -> Vec<String> {
        relation(relations, "q")
            .rows
            .iter()
            .filter(|row| row.role == Role::Filter)
            .map(|row| format!("{}.{}", row.leaf.source, row.leaf.field))
            .collect()
    };
    assert_eq!(filters(&file_lineage(&body)), ["rows.other"]);
    assert_eq!(filters(&project_relations("block", &body)), ["orders.rows"]);
    // A file refuses the call in the let's body as ambiguous (PIE-S2604).
    assert!(checked_file_lineage(&let_body).is_none());
    assert_eq!(
        filters(&project_relations("letbody", &let_body)),
        ["orders.rows"]
    );
}

#[test]
fn a_let_comes_before_a_binder_rows_field_of_its_name() {
    // In an `any` test the check reads the let `qty`, not the field orders.qty
    // (`any_values.rs`), also through a nested test whose two binders both have the field.
    let head = "shape Row:\n    id: Int\n    id_key = unique(id)\n    price: Int\nshape Ord:\n    id: Int\n    item_id: Int\n    qty: Int\n\
source items: Row = postgres.table(\"items\")\nsource orders: Ord = postgres.table(\"orders\")\n\
query q:\n    from items\n    let qty = price + 1\n";
    let single =
        format!("{head}    where any(qty == o.id for o in orders)\n    select:\n        id\n");
    let nested = format!(
        "{head}    where any(any(qty == p.id for p in orders) for o in orders)\n    select:\n        id\n"
    );
    for (name, text) in [("single", &single), ("nested", &nested)] {
        for relations in [file_lineage(text), project_relations(name, text)] {
            let q = relation(&relations, "q");
            let read = q.reads.iter().find(|read| read.location.line == 14);
            assert_eq!(
                read.map(|read| &read.target),
                Some(&Target::Let("qty".to_owned())),
                "{name}"
            );
            let rows: Vec<(String, Vec<String>)> = q
                .rows
                .iter()
                .map(|row| {
                    (
                        format!(
                            "{} {}.{}",
                            row.role.value(),
                            row.leaf.source,
                            row.leaf.field
                        ),
                        row.hops
                            .iter()
                            .map(|hop| format!("{} {}", hop.kind.value(), hop.name))
                            .collect(),
                    )
                })
                .collect();
            assert_eq!(
                rows,
                [
                    ("exists items.price".to_owned(), vec!["let qty".to_owned()]),
                    ("exists orders.id".to_owned(), Vec::new()),
                ],
                "{name}"
            );
        }
    }
}

#[test]
fn project_lineage_reads_the_authored_text() {
    // The check rewrites two-argument max and asof JOINs; lineage reads what the author wrote.
    let readings = "shape Reading:\n    id: Int\n    low: Int\n    high: Int\n\
source readings: Reading = postgres.table(\"readings\")\n\
query bounded:\n    from readings\n    where max(low, high) > 10\n    select:\n        id\n        top = max(low, high)\n";
    let prices = "shape Order:\n    id: Int\n    product_id: Int\n    ordered_at: Timestamp\n\
shape Price:\n    product_id: Int\n    valid_from: Timestamp\n    amount_cents: Int\n    price_key = unique(product_id, valid_from)\n\
source orders: Order = postgres.table(\"shop.orders\")\nsource prices: Price = postgres.table(\"shop.prices\")\n\
query order_prices:\n    from orders\n    let price = prices\n    asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from\n    select:\n        order_id = orders.id\n        price_cents = price.amount_cents\n";
    for (name, text) in [("minmax", readings), ("asof", prices)] {
        assert_eq!(
            summary(&file_lineage(text)),
            summary(&project_relations(name, text)),
            "{name}"
        );
    }
    let top = values(
        relation(&project_relations("minmax", readings), "bounded"),
        "top",
    );
    assert_eq!(
        top.iter()
            .map(|(transform, _, leaf, _)| (transform.as_str(), leaf.clone()))
            .collect::<Vec<_>>(),
        [
            ("computed", Some("readings.low".to_owned())),
            ("computed", Some("readings.high".to_owned()))
        ]
    );
    let roles: Vec<&str> = relation(&project_relations("asof", prices), "order_prices")
        .rows
        .iter()
        .map(|row| row.role.value())
        .collect();
    assert_eq!(roles, ["join"; 4]);
}

#[test]
fn an_upstream_output_without_a_leaf_keeps_its_function_and_hop() {
    let text = "shape Order:\n    id: Int\n    status: Text\nsource orders: Order = postgres.table(\"orders\")\n\
table by_status:\n    from orders\n    group by status\n    select:\n        status\n        total = count()\n\
table ranked:\n    from orders\n    select:\n        id\n        rn = row_number() window(order by id)\n\
table constant:\n    from orders\n    select:\n        c = 1\n\
query report:\n    from by_status\n    select:\n        status\n        total\n\
query shifted:\n    from ranked\n    select:\n        lo = rn - 5\n\
query later:\n    from constant\n    select:\n        c\n";
    let relations = file_lineage(text);
    let none = |transform: &str, function: Option<&str>, hop: &str| {
        vec![(
            transform.to_owned(),
            function.map(str::to_owned),
            None,
            vec![hop.to_owned()],
        )]
    };
    assert_eq!(
        values(relation(&relations, "report"), "total"),
        none("aggregate", Some("count"), "upstream by_status")
    );
    assert_eq!(
        values(relation(&relations, "shifted"), "lo"),
        none("window", Some("row_number"), "upstream ranked")
    );
    assert_eq!(
        values(relation(&relations, "later"), "c"),
        none("literal", None, "upstream constant")
    );
}

#[test]
fn an_ordered_aggregate_keeps_its_order_downstream() {
    let text = "shape Sale:\n    id: Int\n    shop_id: Int\n    plant: Text\n    sold_at: Timestamp\n    sale_key = unique(id)\n\
source sales: Sale = postgres.table(\"nursery.sales\")\n\
table shop_plants:\n    from sales\n    group by shop_id\n    select:\n        shop_id\n        latest_plant = last(plant, order by sold_at, id)\n\
query report:\n    from shop_plants\n    select:\n        shop_id\n        latest = latest_plant\n";
    let found = project_readers("ordered", text, "sales.sold_at");
    let readers: Vec<(String, Option<String>)> = found
        .iter()
        .map(|item| (item.name.clone(), item.output.clone()))
        .collect();
    assert_eq!(
        readers,
        [
            ("shop_plants".to_owned(), Some("latest_plant".to_owned())),
            ("report".to_owned(), Some("latest".to_owned())),
        ]
    );
    assert!(found.iter().all(|item| item.how == Err(Role::Order)));
}

#[test]
fn each_operand_and_each_collected_column_is_a_value_of_the_document() {
    // `project_relations` compares each output's values with what emission compares.
    let text = "shape Row:\n    id: Int\n    n: Int\n\
source a: Row = postgres.table(\"a\")\nsource b: Row = postgres.table(\"b\")\nsource c: Row = postgres.table(\"c\")\n\
query of_a:\n    from a\n    select:\n        k = id\n\
query of_b:\n    from b\n    select:\n        k = n\n\
query of_c:\n    from c\n    select:\n        k = id\n\
query three:\n    union all of_a, of_b, of_c\n\
query gathered:\n    let own:\n        capture c\n        from a\n        where a.n == c.n\n        select:\n            id\n            other = n\n        order by id\n    from c\n    select:\n        id\n        items = collect own\n\
query joined:\n    let own:\n        capture c\n        from a\n        where a.n == c.n\n        select:\n            total = n + c.id\n    from c\n    let o = own\n    cross join o\n    select:\n        id = c.id\n        total = o.total\n";
    let relations = project_relations("operand-values", text);
    let leaves = |name: &str, output: usize| -> BTreeSet<String> {
        let output = &relation(&relations, name).outputs[output];
        (output.values.iter())
            .filter_map(|value| value.leaf.as_ref())
            .map(|leaf| format!("{}.{}", leaf.source, leaf.field))
            .collect()
    };
    assert_eq!(Vec::from_iter(leaves("three", 0)), ["a.id", "b.n", "c.id"]);
    assert_eq!(Vec::from_iter(leaves("gathered", 1)), ["a.id", "a.n"]);
    assert_eq!(Vec::from_iter(leaves("joined", 1)), ["a.n", "c.id"]);
}

#[test]
fn a_collect_keeps_the_order_of_the_relation_it_collects() {
    // The collected value keeps the ORDER BY of the relation it collects (PIE-S2804).
    let text = "shape Row:\n    id: Int\n    id_key = unique(id)\nshape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\n    created_at: Int\n\
source rows: Row = postgres.table(\"rows\")\nsource orders: Order = postgres.table(\"orders\")\n\
query parent:\n    let recent:\n        from orders\n        select:\n            total\n        order by created_at, id\n    from rows\n    select:\n        id\n        nested = collect recent\n";
    let found: Vec<(String, Option<String>, Result<Transform, Role>)> =
        project_readers("collect", text, "orders.created_at")
            .into_iter()
            .map(|item| (item.name, item.output, item.how))
            .collect();
    assert_eq!(
        found,
        [(
            "parent".to_owned(),
            Some("nested".to_owned()),
            Err(Role::Order)
        )]
    );
}

#[test]
fn a_read_that_reaches_a_leaf_twice_in_one_role_is_one_row() {
    // A later WHERE reads a collected value whose let is ordered by a field it collects: the
    // value and its order reach orders.id at one read, one filter row.
    let collected = "shape Row:\n    id: Int\n    id_key = unique(id)\nshape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\n\
source rows: Row = postgres.table(\"rows\")\nsource orders: Order = postgres.table(\"orders\")\n\
query parent:\n    let recent:\n        from orders\n        select:\n            id\n            total\n        order by id\n    from rows\n    select:\n        id\n        nested = collect recent\n\
query result:\n    from parent\n    where len(parent.nested) > 1\n    select:\n        id\n";
    let found: Vec<(String, Option<String>, Result<Transform, Role>)> =
        project_readers("collected", collected, "orders.id")
            .into_iter()
            .map(|item| (item.name, item.output, item.how))
            .collect();
    let nested = Some("nested".to_owned());
    assert_eq!(
        found,
        [
            (
                "parent".to_owned(),
                nested.clone(),
                Ok(Transform::Aggregate)
            ),
            ("parent".to_owned(), nested, Err(Role::Order)),
            ("result".to_owned(), None, Err(Role::Filter)),
        ]
    );
    // The same for a window key that reads an upstream window's value and its order, and for
    // two outputs that read one leaf of a `select distinct`.
    let text = "shape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\nsource orders: Order = postgres.table(\"orders\")\n\
query per:\n    from orders\n    select:\n        id\n        s = sum(total) window(order by total)\n\
query ranked:\n    from per\n    select:\n        id\n        w = rank() window(order by s)\n\
query kept:\n    from orders\n    select distinct:\n        id\n        again = id\n";
    for relations in [file_lineage(text), project_relations("twice", text)] {
        let roles = |rows: &[pietto_metadata::_metadata::lineage::Row]| -> Vec<String> {
            rows.iter()
                .map(|row| format!("{} {}", row.role.value(), row.leaf.field))
                .collect()
        };
        assert_eq!(
            roles(&relation(&relations, "ranked").outputs[1].rows),
            ["window_order total"]
        );
        assert_eq!(roles(&relation(&relations, "kept").rows), ["distinct id"]);
    }
}

#[test]
fn rows_a_scalar_or_in_read_carries_in_sit_at_the_read() {
    let text = format!(
        "{ORDERS}\nquery biggest:\n    from orders\n    where orders.amount > 10\n    select:\n        amount\n    order by amount desc\n    limit 1\n\n\
query mixed:\n    from customers\n    select:\n        id\n        best = scalar biggest.amount\n\n\
query big_buyers:\n    from orders\n    where orders.amount > 100\n    select:\n        customer_id\n\n\
query vip:\n    from customers\n    where customers.id in big_buyers\n    select:\n        id\n"
    );
    let found = project_readers("carried", &text, "orders.amount");
    let at: Vec<(String, String, i64, i64)> = found
        .iter()
        .filter(|item| item.name == "mixed" || item.name == "vip")
        .map(|item| {
            let how = match item.how {
                Ok(transform) => transform.value(),
                Err(role) => role.value(),
            };
            (
                item.name.clone(),
                how.to_owned(),
                item.location.line,
                item.location.column,
            )
        })
        .collect();
    let line = |name: &str| {
        text.lines()
            .position(|line| line.contains(name))
            .map_or(0, |at| at as i64 + 1)
    };
    let (scalar, member) = (line("scalar biggest"), line("in big_buyers"));
    assert_eq!(
        at,
        [
            ("mixed".to_owned(), "rename".to_owned(), scalar, 16),
            ("mixed".to_owned(), "filter".to_owned(), scalar, 16),
            ("mixed".to_owned(), "limit_order".to_owned(), scalar, 16),
            ("vip".to_owned(), "in".to_owned(), member, 11),
        ]
    );
    // The tested relation's own rows enter at the test, which is no read.
    let relations = project_relations("carried", &text);
    for name in ["mixed", "vip"] {
        let reader = relation(&relations, name);
        let carried: Vec<_> = reader
            .outputs
            .iter()
            .flat_map(|output| &output.rows)
            .chain(&reader.rows)
            .filter(|row| row.leaf.field == "amount")
            .collect();
        assert!(!carried.is_empty(), "{name}");
        assert!(
            carried
                .iter()
                .all(|row| row.hops.first().is_some_and(|hop| hop.read.is_none())),
            "{name}"
        );
    }
}

#[test]
fn accepted_programs_the_walk_refused_have_lineage() {
    let unknown = |relations: &[Arc<Relation>], name: &str| -> Vec<&'static str> {
        relation(relations, name)
            .reads
            .iter()
            .filter_map(|read| match read.target {
                Target::Unknown(reason) => Some(reason),
                _ => None,
            })
            .collect()
    };
    // An unqualified field of an `any` binder's row.
    let binder = "shape Row:\n    id: Int\n    id_key = unique(id)\n    price: Int\nshape Ord:\n    id: Int\n    price: Int\n    qty: Int\n\
source items: Row = postgres.table(\"items\")\nsource orders: Ord = postgres.table(\"orders\")\n\
query q:\n    from items\n    where any(qty == 1 for o in orders)\n    select:\n        id\n";
    let rows: Vec<String> = relation(&file_lineage(binder), "q")
        .rows
        .iter()
        .map(|row| {
            format!(
                "{} {}.{}",
                row.role.value(),
                row.leaf.source,
                row.leaf.field
            )
        })
        .collect();
    assert_eq!(rows, ["exists orders.qty"]);
    // A name of a name of a relation.
    let naming = format!(
        "{ORDERS}\nquery q:\n    from orders\n    let c = customers\n    let buyer = c\n    inner join buyer on orders.customer_id == buyer.id\n    select:\n        id = orders.id\n        region = buyer.region\n"
    );
    for relations in [file_lineage(&naming), project_relations("naming", &naming)] {
        assert_eq!(
            values(relation(&relations, "q"), "region")[0].2.as_deref(),
            Some("customers.region")
        );
    }
    // A name no output of a relation over a source without a shape names.
    let implicit = "source items = postgres.table(\"items\")\ntable base:\n    from items\n    select:\n        id\n        lower(email)\n\
query implicit:\n    from base\n    select:\n        id\n        x = lower\n";
    let relations = file_lineage(implicit);
    assert_eq!(
        unknown(&relations, "implicit"),
        ["relation_field_unrepresentable"]
    );
    assert!(values(relation(&relations, "implicit"), "x").is_empty());
    // A table function's column beside an Unnest, and an `in` test of a set's column.
    let series = "shape Row:\n    id: Int\n    id_key = unique(id)\nshape Order:\n    id: Int\n    total: Int\n    id_key = unique(id)\n\
source rows: Row = postgres.table(\"rows\")\nsource orders: Order = postgres.table(\"orders\")\n\
query parent:\n    let recent:\n        from orders\n        select:\n            id\n            total\n        order by id\n    from rows\n    select:\n        id\n        nested = collect recent\n\
query result:\n    from generate_series(1, 3, 1) as g\n    cross join parent\n    let o = unnest(parent.nested)\n    cross join o\n    select:\n        g\n        total = o.total\n\
shape Pair:\n    id: Int\n    key: Int | None\nsource lhs: Pair = postgres.table(\"lhs\")\nsource rhs: Pair = postgres.table(\"rhs\")\n\
query ids:\n    from rhs\n    select id\n\
query u:\n    union all:\n        from ids\n        from ids\n\
query member:\n    from lhs\n    where id in u\n    select:\n        a = lhs.id\n";
    let relations = project_relations("series", series);
    assert_eq!(
        unknown(&relations, "result"),
        [
            "table_function_field_unrepresentable",
            "collection_field_unrepresentable"
        ]
    );
    assert!(unknown(&relations, "member").is_empty());
    // A QUALIFY window with a computed partition key.
    let qualify = "shape Row:\n    id: Int\n    id_key = unique(id)\n    other: Int\nsource rows: Row = postgres.table(\"rows\")\n\
query result:\n    from rows\n    select:\n        id\n    qualify:\n        row_number() window(partition by other + 1 order by id) <= 3\n";
    assert_eq!(
        summary(&file_lineage(qualify)),
        summary(&project_relations("qualify", qualify))
    );
}

#[test]
fn a_def_call_has_one_value_per_argument_read_in_read_order() {
    let text = "shape T:\n    id: Int\n    p: Int\n    q: Int\nsource t: T = postgres.table(\"t\")\n\
def twice(x: Int | None) -> Int | None: return x + x\ndef diff(a: Int, b: Int) -> Int: return b - a\n\
query r:\n    from t\n    select:\n        id\n        doubled = twice(twice(twice(twice(t.p))))\n        x = diff(t.p, t.q)\n";
    for relations in [file_lineage(text), project_relations("defs", text)] {
        let r = relation(&relations, "r");
        let leaves = |output: &str| {
            values(r, output)
                .into_iter()
                .map(|(_, _, leaf, _)| leaf)
                .collect::<Vec<_>>()
        };
        assert_eq!(leaves("doubled"), [Some("t.p".to_owned())]);
        assert_eq!(
            leaves("x"),
            [Some("t.p".to_owned()), Some("t.q".to_owned())]
        );
    }
}
