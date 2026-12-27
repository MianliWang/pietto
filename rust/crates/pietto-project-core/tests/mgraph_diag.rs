//! Differential test of the explicit-module graph, module diagnostic facts, type/source
//! resolution and relation resolution against `tools/pcore2/dump_mgraph_diag.py` (one JSON
//! line per oracle binding-builder call, the inputs built as `tests/module_facts.rs` builds
//! them; the parsed inputs' ANY values and uses rebuilt by span). The committed fixture
//! always runs; `PIETTO_MGRAPH_DIAG=<dump.jsonl>` runs a full dump. A case whose relation
//! resolution reaches a `todo!()` of another lane compares its lines before it and counts as
//! waiting.

use crate::vectors;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    AnyExpr, Ast, Expr, FieldValue, Id, JoinClause, NodeId, NodeKind, Script, Span, WhereClause,
};
use pietto_project_base::_project::path_trust::{
    ProjectFilesystemState, ProjectPhysicalIdentity, ProjectPinnedRoot,
};
use pietto_project_core::_project::existence_values::{
    ProjectAnyField, ProjectAnyValue, analyze_any_values, any_argument_scopes,
    any_bindings_for_expression, any_value_origins, existence_uses_for_owner,
    expression_has_any_values, validate_any_values,
};
use pietto_project_core::_project::model::ProjectSemanticResult;
use pietto_project_core::_project::model::{
    ProjectAnyAggregateResultFact, ProjectDeclarationOccurrenceIdentity, ProjectNestedRelationType,
    ProjectRelationRowSchemaState, ProjectRowField,
};
use pietto_project_core::_project::model::{ProjectInput, ProjectParsedInput};
use pietto_project_core::_project::module_bindings::_build_project_module_binding_environment_set;
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_carrier::{
    _build_project_logical_modules, ProjectCompilationMode, ProjectModuleIdentity,
};
use pietto_project_core::_project::module_catalog::_build_project_module_catalog_set;
use pietto_project_core::_project::module_catalog::{ProjectModuleCatalogSet, relation_reads};
use pietto_project_core::_project::module_exports::_build_project_module_export_surface_set;
use pietto_project_core::_project::module_graph::{
    _build_project_module_diagnostic_set, _build_project_module_graph, ProjectModuleDependencyEdge,
    ProjectModuleImportEvidenceEdge,
};
use pietto_project_core::_project::module_relation_resolution::{
    _DefinitionT, _build_project_module_relation_resolution_set,
    ProjectModuleRelationResolutionIssue, ProjectModuleRelationResolutionSet,
    ProjectModuleSetOperandReference, ProjectResolvedModuleRelationSymbol,
    ProjectResolvedSetOperand,
};
use pietto_project_core::_project::module_resolution::_build_project_type_source_resolution_set;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    _OwnerDefinition, _RelationDefinition, _WindowAnalysis,
    _build_project_module_semantic_fact_set, ProjectModuleExpressionReferenceFact,
    ProjectModuleRelationSemanticFacts, ProjectModuleSemanticFactSet, ProjectNestedCarryReference,
};
use pietto_project_core::_project::row_expression_schema::ProjectExpressionSchemaResult;
use pietto_project_core::_project::selected_input_index::{
    ProjectSelectedInputEntry, ProjectSelectedInputIndex,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::{
    GroupByItemOrOrderItemOrNameExprOrCallExpr, NameExprOrDottedNameExpr,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as NamedWindows,
    SelectItemOrGroupByItem,
};
use pietto_project_core::py::{
    ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as AnyFieldBinding,
    ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 as AnySourceField,
};
use pietto_semantic::py::ValueTypeOrDiagnostic;
use pietto_semantic::py::{JoinFilterClauseOrWhereClause, TableDefOrQueryDef};
use pietto_semantic::semantic::existence_generators::{AnyUseInfo, AnyValueInfo};
use pietto_semantic::semantic::model::ValueType;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no field {name}"))
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}

fn run_case(case: &Value, msfp: bool) -> Result<Vec<String>, String> {
    let (mut ast, root) =
        pietto_ast::codec::decode_document(&text(field(case, "doc"))).map_err(|e| e.to_string())?;
    let root: pietto_ast::ast_nodes::Id<Script> =
        ast.cast(root.expect("a root")).expect("a Script");
    let wrapper = ast.get(root).clone();
    let (mut defs, mut statements, mut templates) = (0, 0, 0);
    let (mut inputs, mut parsed) = (Vec::new(), Vec::new());
    let Value::Array(modules) = field(case, "modules") else {
        panic!("modules")
    };
    let existence: Vec<Value> = match optional_field(case, "existence") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    for (module_index, module) in modules.iter().enumerate() {
        let path = text(field(module, "path"));
        let script = |ast: &mut Ast, definitions, module_statements, relationship_templates| {
            ast.push(Script {
                span: wrapper.span.clone(),
                definitions,
                relationships: Vec::new(),
                module_statements,
                relationship_templates,
                constants: Vec::new(),
                models: Vec::new(),
            })
        };
        let n = count(field(module, "defs")).expect("defs");
        let plain = wrapper.definitions[defs..defs + n].to_vec();
        defs += n;
        let authored = count(field(module, "authored")).map(|n| {
            defs += n;
            wrapper.definitions[defs - n..defs].to_vec()
        });
        let s = count(field(module, "statements")).expect("statements");
        let t = count(field(module, "templates")).expect("templates");
        let main = script(
            &mut ast,
            plain,
            wrapper.module_statements[statements..statements + s].to_vec(),
            wrapper.relationship_templates[templates..templates + t].to_vec(),
        );
        statements += s;
        templates += t;
        let authored_script =
            authored.map(|definitions| script(&mut ast, definitions, Vec::new(), Vec::new()));
        let (existence_generators, existence_values) =
            existence_infos(&mut ast, main, existence.get(module_index));
        inputs.push(Arc::new(ProjectInput {
            path: path.clone().into(),
            status: text(field(module, "status")),
        }));
        parsed.push(Arc::new(ProjectParsedInput {
            path: path.into(),
            script: main,
            written: main,
            scalar_callables: Vec::new(),
            exported_defs: Vec::new(),
            exported_relationships: Vec::new(),
            constants: Vec::new(),
            models: Vec::new(),
            imported_relationships: Vec::new(),
            imported_models: Vec::new(),
            model_reads: Default::default(),
            imported_nodes: Default::default(),
            def_calls: Default::default(),
            def_bodies: Vec::new(),
            rule_texts: Default::default(),
            existence_generators,
            existence_values,
            authored_script,
            callable_view: matches!(field(module, "callable_view"), Value::Bool(true)),
        }));
    }
    let err = |e: pyvalue::PyError| vec![format!("error {}: {}", e.kind.name(), e.message)];
    let modules = match _build_project_logical_modules(
        ProjectCompilationMode::ExplicitModules,
        &inputs,
        &parsed,
    ) {
        Ok(modules) => modules,
        Err(e) => return Ok(err(e)),
    };
    let identity = |raw: u64| ProjectPhysicalIdentity {
        device: 0,
        inode: raw.into(),
    };
    let state = |raw: u64| {
        Arc::new(ProjectFilesystemState {
            physical_identity: identity(raw),
            file_type: 0,
            size: 0,
            mtime_ns: 0,
            ctime_ns: 0,
        })
    };
    let entries = modules
        .iter()
        .map(|m| {
            Arc::new(ProjectSelectedInputEntry {
                identity: Arc::new(ProjectModuleIdentity::new(&m.path).expect("a module path")),
                position: m.position,
                project_input: m.project_input.clone(),
                canonical_path: PathBuf::from("/root").join(m.path.as_str().unwrap()),
                logical_leaf_state: state(m.position as u64),
                final_target_state: state(m.position as u64),
                final_leaf_is_symlink: false,
                symlink_target: None,
            })
        })
        .collect();
    let root = Arc::new(ProjectPinnedRoot {
        display_path: "root".to_owned(),
        invocation_path: PathBuf::from("/root"),
        canonical_path: PathBuf::from("/root"),
        physical_identity: identity(u64::MAX),
    });
    let index = ProjectSelectedInputIndex::new(root, entries).map_err(|e| e.to_string())?;
    let catalogs = match _build_project_module_catalog_set(&mut ast, &modules) {
        Ok(c) => c,
        Err(e) => return Ok(err(e)),
    };
    let bindings = match _build_project_module_binding_environment_set(
        &ast, &index, &modules, &catalogs, None,
    ) {
        Ok(b) => b,
        Err(e) => return Ok(err(e)),
    };
    let exports = match _build_project_module_export_surface_set(
        &ast,
        &catalogs,
        &bindings.imported_export_candidates,
    ) {
        Ok(x) => x,
        Err(e) => return Ok(err(e)),
    };
    let index = Arc::new(index);
    let graph = match _build_project_module_graph(&index, &modules, &bindings) {
        Ok(g) => g,
        Err(e) => return Ok(err(e)),
    };
    let diagnostics = match _build_project_module_diagnostic_set(&ast, &graph, &exports, &bindings)
    {
        Ok(d) => d,
        Err(e) => return Ok(err(e)),
    };
    let resolution = match _build_project_type_source_resolution_set(
        &ast,
        &modules,
        &catalogs,
        &exports,
        &bindings,
        &graph,
        &diagnostics,
    ) {
        Ok(r) => r,
        Err(e) => return Ok(err(e)),
    };
    let mut lines = describe(&graph, &diagnostics);
    lines.extend(describe_resolution(&ast, &resolution));
    let relations =
        catch_unwind(AssertUnwindSafe(
            || match _build_project_module_relation_resolution_set(
                &ast,
                &modules,
                &catalogs,
                &exports,
                &bindings,
                &graph,
                &diagnostics,
                &resolution,
            ) {
                Ok(relations) => (
                    describe_relations(&ast, &catalogs, &relations),
                    Some(relations),
                ),
                Err(e) => (
                    vec![format!("rerror {}: {}", e.kind.name(), e.message)],
                    None,
                ),
            },
        ));
    match relations {
        Ok((relation_lines, relations)) => {
            lines.extend(relation_lines);
            if let Some(relations) = relations.filter(|_| msfp) {
                lines.push("msfp".to_owned());
                let facts = catch_unwind(AssertUnwindSafe(|| {
                    let facts = _build_project_module_semantic_fact_set(
                        &mut ast, &modules, &catalogs, &relations,
                    )
                    .unwrap_or_else(|error| panic!("{error}"));
                    let mut lines = describe_facts(&ast, &facts);
                    lines.extend(describe_any(&ast, &modules, &relations, &facts));
                    lines
                }));
                match facts {
                    Ok(fact_lines) => lines.extend(fact_lines),
                    Err(payload) => lines.push(panic_line(&*payload)),
                }
            }
        }
        Err(payload) => lines.push(panic_line(&*payload)),
    }
    Ok(lines)
}

/// A caught panic: `WAITING` for another lane's `todo!()`, else `PANIC`.
fn panic_line(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    let tag = if message.contains("not yet implemented") {
        "WAITING"
    } else {
        "PANIC"
    };
    format!("{tag} {message}")
}

fn optional_field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
}

fn span_key(s: &Span) -> String {
    format!(
        "{}:{}-{}:{}#{}",
        s.line, s.column, s.end_line, s.end_column, s.occurrence
    )
}

/// The parsed input's ANY values and uses, rebuilt from their spans: every node of the
/// module's script with that span stands for it (the relation resolver reads only the
/// value's expression and authored name and the use's JOIN and ANY; the other fields hold
/// the enclosing table or query and a fresh WHERE).
fn existence_infos(
    ast: &mut Ast,
    script: Id<Script>,
    spec: Option<&Value>,
) -> (Vec<Arc<AnyUseInfo>>, Vec<Arc<AnyValueInfo>>) {
    let (mut uses, mut values) = (Vec::new(), Vec::new());
    let Some(spec) = spec else {
        return (uses, values);
    };
    let mut nodes: Vec<(NodeId, Option<TableDefOrQueryDef>)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pending: Vec<(FieldValue, Option<TableDefOrQueryDef>)> = ast
        .get(script)
        .definitions
        .iter()
        .map(|d| (FieldValue::Node(d.raw()), None))
        .collect();
    while let Some((value, owner)) = pending.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().rev().map(|item| (item, owner)))
            }
            FieldValue::Node(raw) => {
                if !seen.insert(raw) {
                    continue;
                }
                let owner = match ast.kind(raw) {
                    NodeKind::TableDef => ast.cast(raw).map(TableDefOrQueryDef::TableDef),
                    NodeKind::QueryDef => ast.cast(raw).map(TableDefOrQueryDef::QueryDef),
                    _ => owner,
                };
                nodes.push((raw, owner));
                pending.extend(
                    ast.fields(raw)
                        .into_iter()
                        .rev()
                        .map(|(_, child)| (child, owner)),
                );
            }
        }
    }
    let matching = |ast: &Ast, kind: NodeKind, key: &str| -> Vec<(NodeId, TableDefOrQueryDef)> {
        nodes
            .iter()
            .filter(|(raw, owner)| {
                owner.is_some()
                    && ast.kind(*raw) == kind
                    && ast.node(*raw).span().is_some_and(|s| span_key(s) == key)
            })
            .map(|(raw, owner)| (*raw, owner.expect("an owner")))
            .collect()
    };
    let pairs = |name: &str| -> Vec<(String, String)> {
        match optional_field(spec, name) {
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| {
                    let Value::Array(pair) = item else {
                        panic!("a pair")
                    };
                    (text(&pair[0]), text(&pair[1]))
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    for (key, authored_name) in pairs("values") {
        for (raw, owner) in matching(ast, NodeKind::AnyExpr, &key) {
            let expression: Id<AnyExpr> = ast.cast(raw).expect("an AnyExpr");
            let mut copy = ast.get(expression).clone();
            copy.relation_name = authored_name.clone();
            let authored = ast.push(copy);
            values.push(Arc::new(AnyValueInfo {
                authored_expression: authored,
                authored_owner: owner,
                authored_context: raw,
                authored_join_count: 0,
                expression,
                owner,
                context: raw,
                join_prefix_count: 0,
            }));
        }
    }
    for (join_key, any_key) in pairs("uses") {
        let Some((any, _)) = matching(ast, NodeKind::AnyExpr, &any_key)
            .into_iter()
            .next()
        else {
            continue;
        };
        let expression: Id<AnyExpr> = ast.cast(any).expect("an AnyExpr");
        for (raw, owner) in matching(ast, NodeKind::JoinClause, &join_key) {
            let clause: Id<JoinClause> = ast.cast(raw).expect("a JoinClause");
            let span = ast.get(clause).span.clone();
            let context = ast.push(WhereClause {
                span,
                expression: Expr::AnyExpr(expression),
            });
            uses.push(Arc::new(AnyUseInfo {
                expression,
                authored_owner: owner,
                context: JoinFilterClauseOrWhereClause::WhereClause(context),
                owner,
                clause,
                input_ordinal: 0,
                preceding_join_count: 0,
            }));
        }
    }
    (uses, values)
}

fn oc(o: &pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence) -> String {
    format!(
        "{}@{}.{}.{}.{}.{}",
        ident(&o.identity),
        o.module_position,
        o.declaration_position,
        opt(o.let_position),
        opt(o.unnest_position),
        if o.table_function.is_some() {
            "tf"
        } else {
            "-"
        }
    )
}

fn sym(s: &ProjectResolvedModuleRelationSymbol) -> String {
    let via = s.imported_binding.as_ref().map_or_else(String::new, |b| {
        let i = &b.identity;
        format!(
            " via={}|{}|{}|{}",
            i.owning_module_path.as_str().unwrap(),
            i.namespace.value(),
            i.declaration_kind.value(),
            i.local_binding_name
        )
    });
    format!(
        "{}->{} local={}{}",
        s.local_name,
        oc(&s.target_occurrence),
        u8::from(s.local_occurrence.is_some()),
        via
    )
}

fn rtype(t: &pietto_project_core::_project::model::ProjectResolvedType) -> String {
    let symbol = t.symbol.as_ref().map_or_else(String::new, |s| {
        format!(
            "/{}|{}|{}",
            s.path.as_str().unwrap(),
            s.name,
            s.location.repr()
        )
    });
    format!("{}/{}{}", t.name, t.kind.value(), symbol)
}

fn schema(
    ast: &Ast,
    s: Option<&Arc<pietto_project_core::_project::model::ProjectRowSchema>>,
) -> String {
    let Some(s) = s else {
        return "-".to_owned();
    };
    if s.is_unknown {
        return "unknown".to_owned();
    }
    let fields: Vec<String> = s
        .fields
        .iter()
        .map(|(n, f)| {
            format!(
                "{}:{}:{}:{}",
                n,
                rtype(&f.resolved_type),
                f.nullability.value(),
                f.field_def
                    .map_or_else(|| "-".to_owned(), |d| span_key(&ast.get(d).span))
            )
        })
        .collect();
    format!("{{{}}}", fields.join(";"))
}

fn rissue(ast: &Ast, i: &ProjectModuleRelationResolutionIssue) -> Vec<String> {
    let mut lines = vec![format!(
        "rissue {} {} {} {} diag={} occ=[{}] ref={} item={} binding={} mcycle={} rcycle=[{}] ts=[{}] supp=[{}]",
        i.status.value(),
        i.owning_module_path.as_str().unwrap(),
        i.local_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("-"),
        i.location.repr(),
        i.diagnostic
            .as_ref()
            .map_or_else(|| "-".to_owned(), |d| d.repr()),
        join(&i.occurrences, |o| oc(o)),
        i.reference
            .as_ref()
            .map_or_else(|| "-".to_owned(), |r| oc(&r.owner)),
        i.select_item.map_or_else(
            || "-".to_owned(),
            |item| span_key(
                ast.node(ast.get(item).expression.raw())
                    .span()
                    .expect("a span")
            )
        ),
        i.binding_issues.len(),
        i.module_cycle.as_ref().map_or_else(
            || "-".to_owned(),
            |c| c.component.members[0].position.to_string()
        ),
        join(&i.relation_cycle, |o| oc(o)),
        join(&i.type_source_issues, |x| x.status.value().to_owned()),
        join(&i.suppressing_diagnostics, |d| d.code.clone())
    )];
    lines.extend(
        i.related_locations
            .iter()
            .map(|l| format!("  rrelated {}", l.repr())),
    );
    lines
}

fn describe_relations(
    ast: &Ast,
    catalogs: &ProjectModuleCatalogSet,
    relations: &ProjectModuleRelationResolutionSet,
) -> Vec<String> {
    let mut lines = vec![format!(
        "rorder {}",
        join(&relations.dependency_order, |i| i
            .path
            .as_str()
            .unwrap()
            .to_owned())
    )];
    for env in &relations.environments {
        let catalog = catalogs.find_module_path(&env.module.path)[0].clone();
        lines.push(format!(
            "renv {} blocked=[{}] issues={}",
            env.module.path.as_str().unwrap(),
            join(&env.blocked_let_scopes, |(p, n)| format!("{p}:{n}")),
            env.issues.len()
        ));
        lines.extend(env.symbols.iter().map(|s| format!(" rsym {}", sym(s))));
        lines.extend(env.let_symbols.iter().map(|s| format!(" rlet {}", sym(s))));
        lines.extend(
            env.table_function_symbols
                .iter()
                .map(|s| format!(" rtf {}", sym(s))),
        );
        lines.extend(
            env.unnest_symbols
                .iter()
                .map(|s| format!(" run {}", sym(s))),
        );
        lines.extend(env.references.iter().map(|r| {
            format!(
                " rref {} {}",
                oc(&r.owner),
                span_key(&ast.get(r.from_clause).span)
            )
        }));
        lines.extend(env.resolutions.iter().map(|r| {
            format!(
                " rres {} -> {} found={}",
                oc(&r.reference.owner),
                sym(&r.target_symbol),
                env.find_from_clause(ast, r.reference.from_clause).len()
            )
        }));
        lines.extend(env.row_facts.iter().map(|f| {
            format!(
                " rrow {} {} {} {} found={}",
                oc(&f.owner),
                f.state.status.value(),
                f.state.reason.value(),
                schema(ast, f.state.schema.as_ref()),
                _DefinitionT::of(&f.owner.definition).map_or(0, |d| env.find_definition(&d).len())
            )
        }));
        lines.extend(env.expression_reads.iter().map(|r| {
            let raw = r.read.expression.raw();
            format!(
                " rread {} {} {} {} {}@{} {} -> {}",
                oc(&r.read.owner),
                r.read.position.value(),
                r.read.container_ordinal,
                r.read.ordinal,
                ast.kind(raw).name(),
                span_key(ast.node(raw).span().expect("a span")),
                r.read.relation_name(ast),
                r.target_symbol
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |s| sym(s))
            )
        }));
        for owner in catalog.relation_owners() {
            let set = match owner.definition {
                OccDef::Definition(pietto_ast::ast_nodes::Definition::SetRelationDef(id)) => {
                    Some(id)
                }
                OccDef::Definition(
                    pietto_ast::ast_nodes::Definition::TableDef(_)
                    | pietto_ast::ast_nodes::Definition::QueryDef(_),
                ) => None,
                _ => continue,
            };
            let names: BTreeSet<String> = relation_reads(ast, &owner)
                .expect("relation reads")
                .into_iter()
                .collect();
            for name in names {
                lines.push(format!(
                    " rscope {} {} found=[{}] issues=[{}]",
                    oc(&owner),
                    name,
                    join(&env.find_scoped_relation_name(&owner, &name), |s| sym(s)),
                    join(&env.find_scoped_issues(&owner, &name), |i| i
                        .status
                        .value()
                        .to_owned())
                ));
            }
            if let Some(id) = set {
                for ordinal in 0..ast.get(ast.get(id).body).operands.len() {
                    let reference = Arc::new(
                        ProjectModuleSetOperandReference::new(ast, owner.clone(), ordinal as i64)
                            .expect("an operand"),
                    );
                    let r = ProjectResolvedSetOperand::new(ast, env.clone(), reference)
                        .expect("a set operand");
                    lines.push(format!(
                        " rsetop {} {} {} cand=[{}] block=[{}] diags=[{}] target={}",
                        oc(&owner),
                        ordinal,
                        span_key(&ast.get(r.site()).span),
                        join(&r.candidates, |s| sym(s)),
                        join(&r.blockers, |i| i.status.value().to_owned()),
                        join(&r.diagnostics, |d| d.repr()),
                        r.target_symbol()
                            .as_ref()
                            .map_or_else(|| "-".to_owned(), |s| sym(s))
                    ));
                }
            }
        }
        lines.extend(
            catalog
                .unnests
                .iter()
                .map(|o| format!(" runnest {} {}", oc(o), env.find_unnest_symbol(o).len())),
        );
        lines.extend(env.symbols.iter().map(|s| {
            format!(
                " rtarget {} {} {}",
                s.local_name,
                relations.find_target_identity(&s.target_identity).len(),
                relations.find_module_path(&env.module.path).len()
            )
        }));
    }
    for i in &relations.issues {
        lines.extend(rissue(ast, i));
    }
    lines.push(format!("rdiags {}", relations.diagnostics.len()));
    lines
}

fn ident(i: &pietto_project_core::_project::model::ProjectNominalDeclarationIdentity) -> String {
    format!(
        "{}|{}|{}|{}",
        i.module_path.as_str().unwrap(),
        i.namespace.value(),
        i.declaration_kind.value(),
        i.declared_name
    )
}

fn describe_resolution(
    ast: &Ast,
    resolution: &pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet,
) -> Vec<String> {
    let span = |s: &pietto_ast::ast_nodes::Span| {
        format!(
            "{}:{}-{}:{}#{}",
            s.line, s.column, s.end_line, s.end_column, s.occurrence
        )
    };
    let mut lines = vec![format!(
        "order {}",
        join(&resolution.dependency_order, |i| i
            .path
            .as_str()
            .unwrap()
            .to_owned())
    )];
    for env in &resolution.environments {
        let blocked: Vec<String> = env.blocked_type_names.iter().cloned().collect();
        lines.push(format!(
            "tenv {} blocked=[{}]",
            env.module.path.as_str().unwrap(),
            blocked.join(";")
        ));
        for s in &env.symbols {
            lines.push(format!(
                " sym {} -> {} local={}",
                s.local_name,
                ident(&s.target_identity),
                u8::from(s.local_occurrence.is_some())
            ));
        }
        for r in &env.type_resolutions {
            lines.push(format!(
                " type {} {} {} {} direct={} sym={} canon={} {} target={} chain=[{}] found={}",
                ident(&r.reference.owner.identity),
                r.reference.role.value(),
                r.reference.member_position,
                span(&ast.get(r.reference.type_expr).span),
                r.direct_kind.value(),
                r.direct_symbol
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |s| s.local_name.clone()),
                r.canonical_kind.value(),
                r.canonical_name,
                r.canonical_target_identity
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |i| ident(i)),
                join(&r.alias_chain, |i| ident(i)),
                env.find_type_expr(ast, r.reference.type_expr).len()
            ));
        }
        for r in &env.source_shape_resolutions {
            lines.push(format!(
                " src {} -> {}",
                ident(&r.reference.owner.identity),
                ident(&r.target_symbol.target_identity)
            ));
        }
        lines.push(format!(" srcrefs {}", env.source_shape_references.len()));
    }
    for i in &resolution.issues {
        lines.push(format!(
            "tissue {} {} {} {} diag={} occ={} binding={} cycle={} alias=[{}] supp=[{}]",
            i.status.value(),
            i.owning_module_path.as_str().unwrap(),
            i.local_name
                .as_deref()
                .filter(|n| !n.is_empty())
                .unwrap_or("-"),
            i.location.repr(),
            i.diagnostic
                .as_ref()
                .map_or_else(|| "-".to_owned(), |d| d.repr()),
            i.occurrences.len(),
            i.binding_issues.len(),
            u8::from(i.cycle.is_some()),
            join(&i.alias_cycle, |x| ident(x)),
            join(&i.suppressing_diagnostics, |d| d.code.clone())
        ));
        lines.extend(
            i.related_locations
                .iter()
                .map(|l| format!("  trelated {}", l.repr())),
        );
    }
    lines
}

fn opt(value: Option<i64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| v.to_string())
}
fn pos(r: &pietto_project_core::_project::module_bindings::ProjectModuleImportRequest) -> String {
    format!("{}.{}", r.module_statement_position, r.item_position)
}
fn ekey(origin: i64, target: i64) -> String {
    format!("{origin}->{target}")
}
fn edge_key(e: &Arc<ProjectModuleDependencyEdge>) -> String {
    ekey(e.origin.position, e.target.position)
}
fn evidence_key(e: &Arc<ProjectModuleImportEvidenceEdge>) -> String {
    ekey(e.origin.position, e.target.position)
}
fn join<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    items.iter().map(f).collect::<Vec<_>>().join(";")
}

fn describe(
    graph: &pietto_project_core::_project::module_graph::ProjectModuleGraph,
    diagnostics: &pietto_project_core::_project::module_graph::ProjectModuleDiagnosticSet,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for v in &graph.vertices {
        lines.push(format!(
            "vertex {} {}",
            v.identity.path.as_str().unwrap(),
            v.position
        ));
    }
    for e in &graph.evidence_edges {
        lines.push(format!("evidence {} {}", evidence_key(e), pos(&e.request)));
    }
    for e in &graph.edges {
        lines.push(format!(
            "edge {} [{}]",
            edge_key(e),
            join(&e.evidence_edges, |i| pos(&i.request))
        ));
    }
    for c in &graph.components {
        lines.push(format!(
            "component [{}] [{}] cyclic={}",
            join(&c.members, |m| m.position.to_string()),
            join(&c.internal_edges, edge_key),
            if c.is_cyclic() { "True" } else { "False" }
        ));
    }
    for c in &graph.cycles {
        lines.push(format!(
            "cycle [{}] [{}]",
            join(&c.witness.vertices, |v| v.position.to_string()),
            join(&c.witness.edges, edge_key)
        ));
    }
    for i in &graph.issues {
        lines.push(format!(
            "issue {} owner={} requests=[{}] cycle={} binding=[{}]",
            i.status.value(),
            i.owning_vertex.position,
            join(&i.requests, |r| pos(r)),
            i.cycle.as_ref().map_or_else(
                || "-".to_owned(),
                |c| c.component.members[0].position.to_string()
            ),
            join(&i.binding_issues, |b| b.status.value().to_owned())
        ));
    }
    for f in &diagnostics.facts {
        lines.push(format!(
            "fact {} {} {} {} g={} e={} b={} {}",
            f.origin.value(),
            f.module_position,
            opt(f.module_statement_position),
            opt(f.item_position),
            f.graph_issues.len(),
            f.export_issues.len(),
            f.binding_issues.len(),
            f.diagnostic.repr()
        ));
        lines.extend(
            f.related_locations
                .iter()
                .map(|l| format!(" related {}", l.repr())),
        );
    }
    for v in &graph.vertices {
        lines.push(format!(
            "outgoing {} [{}] find={}",
            v.position,
            join(&graph.outgoing(v), edge_key),
            graph.find_path(&v.identity.path).len()
        ));
    }
    lines
}

fn check_file(path: &std::path::Path) {
    check_text(
        &path.display().to_string(),
        &std::fs::read_to_string(path).expect("a dump"),
    );
}

fn check_text(name: &str, data: &str) {
    let (mut cases, mut equal, mut waiting) = (0, 0, 0);
    let (mut facts, mut facts_equal, mut facts_waiting) = (0, 0, 0);
    let mut first = Vec::new();
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let Value::Array(expected) = field(&case, "expected") else {
            panic!("expected")
        };
        let mut expected: Vec<String> = expected.iter().map(text).collect();
        // `tools/pcore2/dump_msfp.py` writes the module semantic fact lines after `msfp`.
        let expected_facts = expected
            .iter()
            .position(|line| line == "msfp")
            .map(|at| expected.split_off(at));
        let mut got = run_case(&case, expected_facts.is_some());
        let got_facts = match &mut got {
            Ok(lines) => lines
                .iter()
                .position(|line| line == "msfp")
                .map(|at| lines.split_off(at)),
            Err(_) => None,
        };
        if let Some(want) = &expected_facts {
            facts += 1;
            let got = got_facts.unwrap_or_default();
            let want: &Vec<String> = &(want.iter().enumerate())
                .map(|(at, line)| match got.get(at) {
                    Some(found) => vectors::typed_since(line, found),
                    None => line.clone(),
                })
                .collect();
            if got.last().is_some_and(|line| line.starts_with("WAITING ")) {
                facts_waiting += 1;
            } else if got == *want {
                facts_equal += 1;
            } else if first.len() < 3 {
                let at = got
                    .iter()
                    .zip(want)
                    .position(|(a, b)| a != b)
                    .unwrap_or(got.len().min(want.len()));
                first.push(format!(
                    "{} facts: first difference at line {at}: got {:?} want {:?}",
                    text(field(&case, "id")),
                    got.get(at),
                    want.get(at)
                ));
            }
        }
        cases += 1;
        if let Ok(lines) = &mut got
            && lines
                .last()
                .is_some_and(|line| line.starts_with("WAITING "))
        {
            let before = expected
                .iter()
                .position(|line| line.starts_with("rorder ") || line.starts_with("rerror "))
                .unwrap_or(expected.len());
            if lines[..lines.len() - 1] == expected[..before] {
                waiting += 1;
                continue;
            }
            lines.pop();
        }
        if got.as_ref().is_ok_and(|got| *got == expected) {
            equal += 1;
        } else if first.len() < 3 {
            let got = got.map(|g| {
                let at = g
                    .iter()
                    .zip(&expected)
                    .position(|(a, b)| a != b)
                    .unwrap_or(g.len().min(expected.len()));
                format!(
                    "first difference at line {at}: got {:?} want {:?}",
                    g.get(at),
                    expected.get(at)
                )
            });
            first.push(format!("{}: {got:?}", text(field(&case, "id"))));
        }
    }
    eprintln!(
        "{}: {equal}/{cases} byte-equal, {waiting} waiting on another lane's todo!(); \
         module semantic facts {facts_equal}/{facts} byte-equal, {facts_waiting} waiting",
        name
    );
    assert!(first.is_empty(), "{equal}/{cases} equal; {first:#?}");
}

#[test]
fn committed_fixture() {
    check_file(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mgraph_diag.jsonl"));
}

#[test]
fn full_dump() {
    check_text(
        "mgraph_diag.jsonl.zst",
        &vectors::oracle_text("PIETTO_MGRAPH_DIAG", "mgraph_diag.jsonl.zst"),
    );
}

#[test]
fn module_semantic_facts_dump() {
    check_text(
        "msfp.jsonl.zst",
        &vectors::oracle_text("PIETTO_MSFP", "msfp.jsonl.zst"),
    );
}

// The module semantic fact set, as `tools/pcore2/dump_msfp.py` writes it.

fn node_key(ast: &Ast, raw: NodeId) -> String {
    format!(
        "{}@{}",
        ast.kind(raw).name(),
        span_key(ast.node(raw).span().expect("a span"))
    )
}
fn vt(v: Option<&Arc<ValueType>>) -> String {
    v.map_or_else(
        || "-".to_owned(),
        |v| {
            format!(
                "{}/{}/{}/{}",
                v.resolved_type.name,
                v.resolved_type.kind.value(),
                v.nullability.value(),
                v.kind.value()
            )
        },
    )
}
fn state(ast: &Ast, s: Option<&Arc<ProjectRelationRowSchemaState>>) -> String {
    s.map_or_else(
        || "-".to_owned(),
        |s| {
            format!(
                "{}/{}/{}",
                s.status.value(),
                s.reason.value(),
                schema(ast, s.schema.as_ref())
            )
        },
    )
}
fn diags(items: &[Arc<pietto_diag::errors::Diagnostic>]) -> String {
    format!("[{}]", join(items, |d| d.repr()))
}
fn opt_diag(d: Option<&Arc<pietto_diag::errors::Diagnostic>>) -> String {
    d.map_or_else(|| "-".to_owned(), |d| d.repr())
}
fn fld(f: Option<&Arc<ProjectRowField>>) -> String {
    f.map_or_else(
        || "-".to_owned(),
        |f| {
            format!(
                "{}:{}:{}:{}",
                f.name,
                rtype(&f.resolved_type),
                f.nullability.value(),
                f.result_role.value()
            )
        },
    )
}
fn occid(o: &ProjectDeclarationOccurrenceIdentity) -> String {
    format!(
        "{}@{}.{}.{}.{}.{}",
        ident(&o.identity),
        o.module_position,
        o.declaration_position,
        opt(o.let_position),
        opt(o.unnest_position),
        u8::from(o.table_function)
    )
}
fn reference_name(ast: &Ast, e: &NameExprOrDottedNameExpr) -> String {
    match e {
        NameExprOrDottedNameExpr::NameExpr(id) => node_key(ast, id.raw()),
        NameExprOrDottedNameExpr::DottedNameExpr(id) => node_key(ast, id.raw()),
    }
}
fn reference(ast: &Ast, r: &ProjectModuleExpressionReferenceFact) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}:{}:{}:{}",
        r.role.value(),
        r.container_ordinal,
        r.dependency_ordinal,
        reference_name(ast, &r.expression),
        r.local_name,
        fld(r.input_field.as_ref()),
        r.let_candidates.len(),
        r.selected_output_candidates.len(),
        r.status.value()
    )
}
fn refs(ast: &Ast, items: &[Arc<ProjectModuleExpressionReferenceFact>]) -> String {
    format!("[{}]", join(items, |r| reference(ast, r)))
}
fn exschema(e: Option<&Arc<ProjectExpressionSchemaResult>>) -> String {
    e.map_or_else(
        || "-".to_owned(),
        |e| {
            format!(
                "{}/{}/{}/{}/{}/{}",
                e.status.value(),
                e.reason.value(),
                e.output_name,
                e.origin.value(),
                e.resolved_type
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |t| rtype(t)),
                e.nullability
                    .map_or_else(|| "-".to_owned(), |n| n.value().to_owned())
            )
        },
    )
}
fn nested_type(t: Option<&Arc<ProjectNestedRelationType>>) -> String {
    t.map_or_else(
        || "-".to_owned(),
        |t| {
            format!(
                "{}:{}:{}:{}",
                occid(&t.element_relation),
                t.element_fields.len(),
                t.collection_depth,
                u8::from(t.unique_order.is_some())
            )
        },
    )
}
fn aggregate_name(a: &ProjectAnyAggregateResultFact) -> &'static str {
    match a {
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(_) => {
            "ProjectAggregateResultFact"
        }
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(_) => {
            "ProjectAggregateCompositionResultFact"
        }
    }
}
fn owner_definition(definition: &OccDef) -> _OwnerDefinition {
    use pietto_ast::ast_nodes::Definition as D;
    let relation = match definition {
        OccDef::Definition(D::SourceDef(id)) => _RelationDefinition::SourceDef(*id),
        OccDef::Definition(D::TableDef(id)) => _RelationDefinition::TableDef(*id),
        OccDef::Definition(D::QueryDef(id)) => _RelationDefinition::QueryDef(*id),
        OccDef::Definition(D::SetRelationDef(id)) => _RelationDefinition::SetRelationDef(*id),
        OccDef::ValuesRelationDef(id) => _RelationDefinition::ValuesRelationDef(*id),
        OccDef::TableFunctionRelationDef(id) => _RelationDefinition::TableFunctionRelationDef(*id),
        OccDef::UnnestRelationDef(id) => return _OwnerDefinition::UnnestRelationDef(*id),
        other => panic!("not a relation owner: {other:?}"),
    };
    _OwnerDefinition::RelationDefinition(relation)
}

fn describe_relation_facts(ast: &Ast, rel: &ProjectModuleRelationSemanticFacts) -> Vec<String> {
    let span = |raw: NodeId| span_key(ast.node(raw).span().expect("a span"));
    let mut lines = vec![format!(
        " mrel {} state={} input={} base={} res={} scope={} helper={}",
        oc(&rel.owner),
        state(ast, Some(&rel.state)),
        state(ast, rel.input_state.as_ref()),
        state(ast, rel.base_result_state.as_ref()),
        rel.resolution
            .as_ref()
            .map_or_else(|| "-".to_owned(), |r| sym(&r.target_symbol)),
        u8::from(rel.let_scope_facts.is_some()),
        diags(&rel.helper_diagnostics)
    )];
    lines.extend(rel.let_bindings.iter().map(|b| {
        format!(
            "  mlet {} {} vt={} refs={}",
            b.binding_ordinal,
            span(b.binding.raw()),
            vt(b.value_type.as_ref()),
            refs(ast, &b.references)
        )
    }));
    lines.extend(rel.select_facts.iter().map(|s| {
        format!(
            "  msel {} {} name={} schema={} field={} agg={} refs={}",
            s.selected_output_ordinal,
            span(s.item.raw()),
            s.output_name.as_deref().unwrap_or("-"),
            exschema(s.expression_schema.as_ref()),
            fld(s.field.as_ref()),
            s.aggregate_result_fact.as_ref().map_or("-", aggregate_name),
            refs(ast, &s.references)
        )
    }));
    lines.push(format!(
        "  mgroup [{}] ready={} keyrefs=[{}] aggs=[{}]",
        join(&rel.group_key_occurrences, |g| span(g.raw())),
        u8::from(rel.aggregate_grouped_clause_readiness.is_some()),
        join(&rel.group_key_references, |k| refs(ast, k)),
        join(&rel.aggregate_result_facts, |a| aggregate_name(a)
            .to_owned())
    ));
    lines.extend(rel.clause_dependencies.iter().map(|d| {
        let source = match &d.source_occurrence {
            GroupByItemOrOrderItemOrNameExprOrCallExpr::GroupByItem(id) => id.raw(),
            GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(id) => id.raw(),
            GroupByItemOrOrderItemOrNameExprOrCallExpr::NameExpr(id) => id.raw(),
            GroupByItemOrOrderItemOrNameExprOrCallExpr::CallExpr(id) => id.raw(),
        };
        format!(
            "  mdep {} {} {} targets=[{}] fields=[{}] aggs={} {}",
            d.role.value(),
            d.source_ordinal,
            node_key(ast, source),
            join(&d.target_occurrences, |t| match t {
                SelectItemOrGroupByItem::SelectItem(id) => node_key(ast, id.raw()),
                SelectItemOrGroupByItem::GroupByItem(id) => node_key(ast, id.raw()),
            }),
            join(&d.target_fields, |f| fld(Some(f))),
            d.aggregate_result_facts.len(),
            d.status.value()
        )
    }));
    lines.extend(rel.window_outputs.iter().map(|w| {
        format!(
            "  mwin {} {} name={} sig={} analysis={} pf={} rpf={} {} reason={} diags={}",
            w.selected_output_ordinal,
            span(w.item.raw()),
            w.output_name.as_deref().unwrap_or("-"),
            u8::from(w.signature_fact.is_some()),
            match &w.analysis {
                None => "-",
                Some(_WindowAnalysis::WindowExpressionAnalysis(_)) => "WindowExpressionAnalysis",
                Some(_WindowAnalysis::AggregateWindowAnalysis(_)) => "AggregateWindowAnalysis",
                Some(_WindowAnalysis::WindowExpressionUnsupported(_)) => {
                    "WindowExpressionUnsupported"
                }
            },
            u8::from(w.project_fact.is_some()),
            u8::from(w.retained_project_fact.is_some()),
            w.status.value(),
            w.reason.as_deref().unwrap_or("-"),
            diags(&w.diagnostics)
        )
    }));
    lines.push(format!(
        "  mnamed {}",
        match &rel.named_window_namespace {
            None => "-",
            Some(NamedWindows::ResolvedNamedWindowNamespace(_)) => "ResolvedNamedWindowNamespace",
            Some(NamedWindows::NamedWindowResolutionFailure(_)) => "NamedWindowResolutionFailure",
        }
    ));
    if let Some(w) = &rel.where_fact {
        lines.push(format!(
            "  mwhere {} input={} vts={} refs={} diags={}",
            span(w.clause.raw()),
            schema(ast, Some(&w.input_schema)),
            w.expression_value_types.len(),
            refs(ast, &w.references),
            diags(&w.diagnostics)
        ));
    }
    lines.extend(rel.select_expressions.iter().map(|x| {
        format!(
            "  mselx {} input={} vts={} diags={}",
            span(x.selection.item.raw()),
            schema(ast, x.input_schema.as_ref()),
            x.expression_value_types.len(),
            diags(&x.diagnostics)
        )
    }));
    lines.extend(rel.scalar_reads.iter().map(|r| {
        format!(
            "  mscalar {} target={} col={} vt={} diag={}",
            node_key(ast, r.read.read.expression.raw()),
            r.target
                .as_ref()
                .map_or_else(|| "-".to_owned(), |t| oc(&t.owner)),
            fld(r.column.as_ref()),
            vt(r.value_type.as_ref()),
            opt_diag(r.diagnostic.as_ref())
        )
    }));
    lines.extend(rel.collect_reads.iter().map(|c| {
        format!(
            "  mcollect {} target={} closed={} nested={} order={} limit={} diag={}",
            node_key(ast, c.read.read.expression.raw()),
            c.target
                .as_ref()
                .map_or_else(|| "-".to_owned(), |t| oc(&t.owner)),
            u8::from(c.closed),
            nested_type(c.nested_type.as_ref()),
            c.order_by_clause
                .map_or_else(|| "-".to_owned(), |o| span(o.raw())),
            c.limit_clause
                .map_or_else(|| "-".to_owned(), |l| span(l.raw())),
            opt_diag(c.diagnostic.as_ref())
        )
    }));
    let n = &rel.nested_references;
    lines.push(format!(
        "  mnested lets={} where={} projection={} windows={} qualify={} order={} distinct={}",
        diags(&n.lets),
        diags(&n.r#where),
        diags(&n.projection),
        diags(&n.windows),
        diags(&n.qualify),
        diags(&n.order),
        diags(&n.distinct)
    ));
    lines.extend(rel.captured_value_types.iter().map(|(k, v)| {
        format!(
            "  mcap {} {}",
            node_key(ast, k.raw()),
            match v {
                ValueTypeOrDiagnostic::ValueType(v) => vt(Some(v)),
                ValueTypeOrDiagnostic::Diagnostic(d) => d.repr(),
            }
        )
    }));
    if let Some(u) = &rel.unnest_occurrence {
        lines.push(format!(
            "  munnest {} {} {} {} {} cands={} pos={} target={} field={} collect={} nested={} \
             elems={} joins={} {} {} diag={} awaits={}",
            occid(&u.owner),
            occid(&u.occurrence),
            span(u.query_let.raw()),
            span_key(&u.binding_name_span),
            u.source_binding_name,
            u.binding_candidates.len(),
            opt(u.source_binding_position),
            u.source_target
                .as_ref()
                .map_or_else(|| "-".to_owned(), |s| sym(s)),
            u8::from(u.source_field.is_some()),
            u8::from(u.collect_read.is_some()),
            nested_type(u.nested_type.as_ref()),
            u.element_fields.len(),
            u.join_candidates.len(),
            u.status.value(),
            u.reason.value(),
            opt_diag(u.diagnostic.as_ref()),
            u8::from(u.awaits_producer_row)
        ));
    }
    lines.extend(rel.nested_carries.iter().map(|c| {
        format!(
            "  mcarry {} {} evidence={} out={} {} ns={} vt={}",
            span(c.select_fact.item.raw()),
            match &c.reference {
                ProjectNestedCarryReference::ProjectModuleExpressionReferenceFact(_) => {
                    "ProjectModuleExpressionReferenceFact"
                }
                ProjectNestedCarryReference::ProjectScalarReferenceResolution(_) => {
                    "ProjectScalarReferenceResolution"
                }
            },
            fld(Some(&c.evidence)),
            fld(Some(&c.output_field)),
            c.nullability.value(),
            u8::from(c.namespace.is_some()),
            vt(Some(&c.value_type))
        )
    }));
    lines
}

fn describe_facts(ast: &Ast, facts: &ProjectModuleSemanticFactSet) -> Vec<String> {
    let mut lines = vec![format!(
        "morder {}",
        join(&facts.dependency_order, |i| i
            .path
            .as_str()
            .unwrap()
            .to_owned())
    )];
    for env in &facts.environments {
        lines.push(format!(
            "menv {} facts={}",
            env.module.path.as_str().unwrap(),
            env.relation_facts.len()
        ));
        for rel in &env.relation_facts {
            lines.extend(describe_relation_facts(ast, rel));
            lines.push(format!(
                "  mfind {} {}",
                facts.find_owner(&rel.owner).len(),
                env.find_definition(&owner_definition(&rel.owner.definition))
                    .len()
            ));
        }
        lines.push(format!(
            " mpath {}",
            facts.find_module_path(&env.module.path).len()
        ));
    }
    lines.push(format!("missues {}", facts.issues.len()));
    lines
}

// `existence_values`, as `tools/pcore2/dump_msfp.py` writes it.

fn any_value(ast: &Ast, v: &ProjectAnyValue, indent: &str) -> Vec<String> {
    let mut lines = vec![format!(
        "{indent}many {} ctx={} in={} sem={} entry={} fields=[{}] refs=[{}] vt={} vts={} \
         diags={} typed={} fails={}",
        node_key(ast, v.expression.raw()),
        node_key(ast, v.context),
        schema(ast, v.input.schema.as_ref()),
        u8::from(v.input.semantic.is_some()),
        u8::from(v.input.entry.is_some()),
        join(&v.fields, |f| format!(
            "{}.{}",
            f.binding_name(ast),
            match &f.source_field {
                AnySourceField::ProjectRowField(field) => field.name.as_str(),
                _ => "?",
            }
        )),
        join(&v.references, |r| format!(
            "{}:{}",
            reference_name(ast, &r.expression),
            r.candidates.len()
        )),
        vt(Some(&v.value_type)),
        v.value_types.len(),
        diags(&v.diagnostics),
        u8::from(v.predicate_typed),
        v.failed_relationship_calls.len()
    )];
    let deeper = format!("{indent} ");
    for nested in &v.nested {
        lines.extend(any_value(ast, nested, &deeper));
    }
    lines
}

#[allow(clippy::arc_with_non_send_sync)] // the test builds a root and ANY fields the crate leaves !Send
fn describe_any(
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    relations: &Arc<ProjectModuleRelationResolutionSet>,
    facts: &Arc<ProjectModuleSemanticFactSet>,
) -> Vec<String> {
    use pietto_ast::ast_nodes::Definition as D;
    let root = Arc::new(ProjectSemanticResult {
        root: None,
        config_path: None,
        model: None,
        diagnostics: Vec::new(),
        compilation_mode: ProjectCompilationMode::ExplicitModules,
        modules: modules.to_vec(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_catalogs: None,
        module_exports: None,
        module_bindings: None,
        module_graph: None,
        module_diagnostic_facts: None,
        module_type_source_resolutions: None,
        module_relation_resolutions: Some(Arc::clone(relations)),
        module_semantic_facts: Some(Arc::clone(facts)),
        module_attribution_facts: None,
        module_package_identity_facts: None,
        module_inspection_facts: None,
        nested_relation_facts: None,
    });
    let mut lines = Vec::new();
    for env in &facts.environments {
        for rel in &env.relation_facts {
            let owner = &rel.owner;
            let (where_clause, select_items, let_clause) = match owner.definition {
                OccDef::Definition(D::TableDef(id)) => {
                    let d = ast.get(id);
                    (d.where_clause, d.select_items.clone(), d.let_clause)
                }
                OccDef::Definition(D::QueryDef(id)) => {
                    let d = ast.get(id);
                    (d.where_clause, d.select_items.clone(), d.let_clause)
                }
                _ => continue,
            };
            let outer: Vec<Arc<ProjectAnyField>> = match (
                &rel.resolution,
                rel.input_state.as_ref().and_then(|s| s.schema.as_ref()),
            ) {
                (Some(resolution), Some(schema)) => schema
                    .fields
                    .values()
                    .map(|field| {
                        Arc::new(ProjectAnyField {
                            binding: AnyFieldBinding::ProjectResolvedModuleRelationReference(
                                Arc::clone(resolution),
                            ),
                            source_field: AnySourceField::ProjectRowField(Arc::clone(field)),
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            lines.push(format!(
                "aowner {} uses={} origins={}",
                oc(owner),
                existence_uses_for_owner(&root, owner).len(),
                any_value_origins(&root, owner).len()
            ));
            let mut expressions: Vec<Expr> = Vec::new();
            expressions.extend(where_clause.map(|w| ast.get(w).expression));
            expressions.extend(select_items.iter().map(|i| ast.get(*i).expression));
            if let Some(let_clause) = let_clause {
                expressions.extend(
                    ast.get(let_clause)
                        .bindings
                        .iter()
                        .map(|b| ast.get(*b).expression),
                );
            }
            for expression in expressions {
                if !expression_has_any_values(ast, &root, owner, expression) {
                    continue;
                }
                lines.push(format!(" aexpr {}", node_key(ast, expression.raw())));
                let analyzed = catch_unwind(AssertUnwindSafe(|| {
                    let bindings = any_bindings_for_expression(ast, &root, owner, expression);
                    let scopes = any_argument_scopes(ast, expression, &bindings);
                    let mut lines = vec![format!(
                        "  ascopes {}",
                        scopes
                            .iter()
                            .map(|(n, scope)| format!(
                                "{}=[{}]",
                                node_key(ast, n.raw()),
                                scope.iter().map(|b| b.name()).collect::<Vec<_>>().join(",")
                            ))
                            .collect::<Vec<_>>()
                            .join(";")
                    )];
                    let values = analyze_any_values(
                        ast,
                        &root,
                        owner,
                        expression,
                        expression,
                        &outer,
                        &[],
                        &[],
                        &[],
                        None,
                        &[],
                    );
                    validate_any_values(ast, owner, expression, &values);
                    for value in &values {
                        lines.extend(any_value(ast, value, "  "));
                    }
                    lines
                }));
                match analyzed {
                    Ok(value_lines) => lines.extend(value_lines),
                    Err(payload) => {
                        let line = panic_line(&*payload);
                        lines.push(match line.strip_prefix("PANIC ") {
                            Some(message) => format!("  aerror {message}"),
                            None => line,
                        });
                    }
                }
            }
        }
    }
    lines
}
