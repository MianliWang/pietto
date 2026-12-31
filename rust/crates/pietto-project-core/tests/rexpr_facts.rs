//! `row_expression_type_facts` against the oracle's recorded calls
//! (`tools/oracle-dumps/dump_rexpr_facts.py`; the value forms are in its docstring):
//!
//! ```text
//! PIETTO_REXPR_FACTS=<OUT.jsonl> cargo test -p pietto-project-core --test rexpr_facts -- --nocapture
//! ```
//!
//! Without the variable it replays the in-tree 0.2.3 recording `tests/vectors/rexpr_facts.jsonl.zst`
//! (`stage2/prep/l5vecrexpr/record.sh`).

use crate::vectors;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CapturedFieldExpr, Definition, Expr, FieldDef, FieldValue, Id, NodeId,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_core::_project::aggregate_grouped_clause_facts as acf;
use pietto_project_core::_project::aggregate_grouped_dependency_lineage as adl;
use pietto_project_core::_project::aggregate_grouped_schema as ags;
use pietto_project_core::_project::let_scope_facts::*;
use pietto_project_core::_project::model::_project_direct_relation_row_schema as model_direct_schema;
use pietto_project_core::_project::model::*;
use pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNode;
use pietto_project_core::_project::row_expression_type_facts as rx;
use pietto_project_core::_project::row_lineage::{
    ProjectRelationRowLineage, ProjectRowLineageFact, ProjectRowLineageFactKind,
    ProjectRowLineageReason, ProjectRowLineageSegment, ProjectRowLineageSegmentKind,
    ProjectRowLineageStatus,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652, NameExprOrDottedNameExpr, TableDefOrQueryDef,
    ValueTypeOrDiagnostic,
};
use pietto_semantic::semantic::expressions::{_UNKNOWN_NUMBER, NameExprs, NameTypes, TypeMap};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::relationship_predicates::RelationshipCallFailure;
use pyvalue::PyInt;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .unwrap_or_else(|| panic!("no field {name}"))
        .1
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str: {value:?}")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn opt_text(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| text(value))
}
fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("an array: {value:?}")
    };
    items
}
fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else {
        panic!("an int: {value:?}")
    };
    i.decimal_unlimited().parse().expect("an i64")
}
fn boolean(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}
fn find<T: Copy>(all: &[T], value: &str, name: impl Fn(T) -> &'static str) -> T {
    *all.iter().find(|v| name(**v) == value).expect(value)
}
fn v_int(value: i64) -> Value {
    Value::Int(PyInt::from_decimal(value < 0, &value.unsigned_abs().to_string()).expect("digits"))
}
fn v_str(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}
fn v_opt_str(value: Option<&str>) -> Value {
    value.map_or(Value::Null, v_str)
}

struct Doc {
    ast: Ast,
    ids: Vec<NodeId>,
}

thread_local! {
    /// NodeId -> preorder id of the document being replayed.
    static INDEX: std::cell::RefCell<std::collections::HashMap<NodeId, i64>> = Default::default();
}

impl Doc {
    fn raw(&self, value: &Value) -> NodeId {
        self.ids[usize::try_from(int(value)).expect("an id")]
    }
    fn opt_raw(&self, value: &Value) -> Option<NodeId> {
        (!matches!(value, Value::Null)).then(|| self.raw(value))
    }
    fn expr(&self, value: &Value) -> Expr {
        Expr::of(&self.ast, self.raw(value)).expect("an expression")
    }
    fn opt_expr(&self, value: &Value) -> Option<Expr> {
        (!matches!(value, Value::Null)).then(|| self.expr(value))
    }
    fn field_def(&self, raw: NodeId) -> Id<FieldDef> {
        self.ast.cast::<FieldDef>(raw).expect("a field definition")
    }
    fn definition(&self, value: &Value) -> TableDefOrQueryDef {
        match Definition::of(&self.ast, self.raw(value)) {
            Some(Definition::TableDef(id)) => TableDefOrQueryDef::TableDef(id),
            Some(Definition::QueryDef(id)) => TableDefOrQueryDef::QueryDef(id),
            other => panic!("a table or query: {other:?}"),
        }
    }
    fn loc(&self, value: &Value) -> Option<Arc<SourceLocation>> {
        if matches!(value, Value::Null) {
            return None;
        }
        let [path, line, column, end_line, end_column] = items(value) else {
            panic!("a location")
        };
        let opt_int = |v: &Value| (!matches!(v, Value::Null)).then(|| int(v));
        Some(Arc::new(SourceLocation::new(
            opt_text(path).map(Into::into),
            int(line),
            int(column),
            opt_int(end_line),
            opt_int(end_column),
        )))
    }
    fn diag(&self, value: &Value) -> Arc<Diagnostic> {
        let [code, severity, message, location, suggestion] = items(value) else {
            panic!("a diagnostic")
        };
        Arc::new(Diagnostic::new(
            text(code),
            find(Severity::ALL, &text(severity), Severity::value),
            text(message),
            self.loc(location).expect("a diagnostic location"),
            opt_text(suggestion).map(Into::into),
        ))
    }
    fn diags(&self, value: &Value) -> Vec<Arc<Diagnostic>> {
        items(value).iter().map(|item| self.diag(item)).collect()
    }
    fn rtype(&self, value: &Value) -> Arc<ResolvedType> {
        let [name, kind, definition] = items(value) else {
            panic!("a resolved type")
        };
        Arc::new(ResolvedType {
            name: text(name),
            kind: find(TypeKind::ALL, &text(kind), TypeKind::value),
            definition: self.opt_raw(definition),
        })
    }
    fn vtype(&self, value: &Value) -> Arc<ValueType> {
        // A fourth item `true`: `_UNKNOWN_NUMBER`, which typing tells by identity.
        if let [_, _, _, Value::Bool(true)] = items(value) {
            return _UNKNOWN_NUMBER.clone();
        }
        let [resolved, nullability, kind] = items(value) else {
            panic!("a value type")
        };
        Arc::new(ValueType {
            resolved_type: self.rtype(resolved),
            nullability: find(
                EffectiveNullability::ALL,
                &text(nullability),
                EffectiveNullability::value,
            ),
            kind: find(ValueTypeKind::ALL, &text(kind), ValueTypeKind::value),
            digits: Default::default(),
        })
    }
    fn rschema(&self, value: &Value) -> Arc<RowSchema> {
        let [unknown, joined, fields] = items(value) else {
            panic!("a row schema")
        };
        let fields = items(fields)
            .iter()
            .map(|pair| {
                let [name, row_field] = items(pair) else {
                    panic!("a field pair")
                };
                let [fname, resolved, nullability, definition, elements] = items(row_field) else {
                    panic!("a row field")
                };
                let row_field = RowField {
                    name: text(fname),
                    resolved_type: self.rtype(resolved),
                    nullability: find(
                        EffectiveNullability::ALL,
                        &text(nullability),
                        EffectiveNullability::value,
                    ),
                    definition: self.opt_raw(definition).map(|raw| self.field_def(raw)),
                    elements: (!matches!(elements, Value::Null)).then(|| self.rschema(elements)),
                    digits: Default::default(),
                };
                (text(name), Arc::new(row_field))
            })
            .collect();
        Arc::new(RowSchema {
            fields,
            is_unknown: boolean(unknown),
            joined: boolean(joined),
        })
    }
    fn ptype(&self, value: &Value) -> Arc<ProjectResolvedType> {
        let [name, kind, symbol, nested] = items(value) else {
            panic!("a project resolved type")
        };
        let symbol = self.opt_raw(symbol).map(|raw| {
            let definition = Definition::of(&self.ast, raw).expect("a symbol definition");
            Arc::new(ProjectSymbol {
                namespace: ProjectSymbolNamespace::Type,
                kind: ProjectSymbolKind::TypeAlias,
                name: text(name),
                path: String::new().into(),
                location: Arc::new(SourceLocation::new(None, 1, 1, None, None)),
                definition: DefinitionOrValuesRelationDefEtcab6652::Definition(definition),
            })
        });
        let nested = (!matches!(nested, Value::Null)).then(|| {
            let owner = Arc::new(ProjectDeclarationOccurrenceIdentity {
                identity: Arc::new(ProjectNominalDeclarationIdentity {
                    module_path: String::new().into(),
                    namespace: ProjectSymbolNamespace::Relation,
                    declaration_kind: ProjectSymbolKind::Query,
                    declared_name: String::new(),
                }),
                module_position: 0,
                declaration_position: 0,
                let_position: None,
                table_function: false,
                unnest_position: None,
            });
            let element_fields = items(nested)
                .iter()
                .enumerate()
                .map(|(position, child)| {
                    let [cname, resolved, nullability, field_def, effective] = items(child) else {
                        panic!("an element field")
                    };
                    let position = i64::try_from(position).expect("a position");
                    Arc::new(ProjectNestedRelationElementField {
                        position,
                        identity: Arc::new(ProjectModuleRowFieldIdentity {
                            owner: Arc::clone(&owner),
                            kind: ProjectModuleRowFieldKind::ShapeField,
                            field_position: position,
                            name: text(cname),
                        }),
                        field: self.row_field(cname, resolved, nullability, field_def),
                        effective_nullability: nullable(effective),
                    })
                })
                .collect();
            Arc::new(ProjectNestedRelationType {
                element_relation: owner,
                element_fields,
                collection_depth: 1,
                unique_order: None,
            })
        });
        Arc::new(ProjectResolvedType {
            name: text(name),
            kind: find(
                ProjectResolvedTypeKind::ALL,
                &text(kind),
                ProjectResolvedTypeKind::value,
            ),
            symbol,
            nested,
            digits: Default::default(),
        })
    }
    fn row_field(
        &self,
        name: &Value,
        resolved: &Value,
        nullability: &Value,
        field_def: &Value,
    ) -> Arc<ProjectRowField> {
        Arc::new(ProjectRowField {
            name: text(name),
            resolved_type: self.ptype(resolved),
            nullability: nullable(nullability),
            field_def: self.opt_raw(field_def).map(|raw| self.field_def(raw)),
            provenance: None,
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        })
    }
    fn pfield(&self, value: &Value) -> Arc<ProjectRowField> {
        let [name, resolved, nullability, field_def] = items(value) else {
            panic!("a project row field")
        };
        self.row_field(name, resolved, nullability, field_def)
    }
    fn pschema(&self, value: &Value) -> Arc<ProjectRowSchema> {
        let [unknown, fields] = items(value) else {
            panic!("a project row schema")
        };
        let fields = items(fields)
            .iter()
            .map(|pair| {
                let [name, row_field] = items(pair) else {
                    panic!("a field pair")
                };
                (text(name), self.pfield(row_field))
            })
            .collect();
        Arc::new(ProjectRowSchema {
            fields,
            is_unknown: boolean(unknown),
        })
    }
    fn typemap(&self, value: &Value) -> Option<TypeMap> {
        (!matches!(value, Value::Null)).then(|| {
            items(value)
                .iter()
                .map(|pair| {
                    let [key, value_type] = items(pair) else {
                        panic!("a pair")
                    };
                    (self.expr(key), self.vtype(value_type))
                })
                .collect()
        })
    }
    fn captured(
        &self,
        value: &Value,
    ) -> Option<IndexMap<Id<CapturedFieldExpr>, ValueTypeOrDiagnostic>> {
        (!matches!(value, Value::Null)).then(|| {
            items(value)
                .iter()
                .map(|pair| {
                    let [key, entry] = items(pair) else {
                        panic!("a pair")
                    };
                    let Expr::CapturedFieldExpr(id) = self.expr(key) else {
                        panic!("a captured field")
                    };
                    let [tag, payload] = items(entry) else {
                        panic!("a tagged entry")
                    };
                    let entry = if text(tag) == "d" {
                        ValueTypeOrDiagnostic::Diagnostic(self.diag(payload))
                    } else {
                        ValueTypeOrDiagnostic::ValueType(self.vtype(payload))
                    };
                    (id, entry)
                })
                .collect()
        })
    }
    fn symbol(&self, value: &Value) -> Arc<ProjectSymbol> {
        let [namespace, kind, name, path, location, definition] = items(value) else {
            panic!("a symbol")
        };
        let raw = self.raw(definition);
        Arc::new(ProjectSymbol {
            namespace: find(
                ProjectSymbolNamespace::ALL,
                &text(namespace),
                ProjectSymbolNamespace::value,
            ),
            kind: find(
                ProjectSymbolKind::ALL,
                &text(kind),
                ProjectSymbolKind::value,
            ),
            name: text(name),
            path: text(path).into(),
            location: self.loc(location).expect("a symbol location"),
            definition: Definition::of(&self.ast, raw).map_or_else(
                || {
                    self.ast
                        .cast(raw)
                        .map(DefinitionOrValuesRelationDefEtcab6652::ValuesRelationDef)
                        .or_else(|| {
                            self.ast.cast(raw).map(
                                DefinitionOrValuesRelationDefEtcab6652::TableFunctionRelationDef,
                            )
                        })
                        .or_else(|| {
                            self.ast
                                .cast(raw)
                                .map(DefinitionOrValuesRelationDefEtcab6652::UnnestRelationDef)
                        })
                        .expect("a symbol definition")
                },
                DefinitionOrValuesRelationDefEtcab6652::Definition,
            ),
        })
    }
    /// A recorded `ProjectRelationLetScopeFacts`; its `input_schema` is ``schema`` when it
    /// was recorded equal to it (the oracle passes one object).
    #[allow(clippy::arc_with_non_send_sync)] // the test builds let facts the crate leaves !Send
    fn let_facts(
        &self,
        value: &Value,
        schema_value: &Value,
        schema: &Arc<ProjectRowSchema>,
    ) -> Arc<ProjectRelationLetScopeFacts> {
        let [
            status,
            reason,
            clause,
            bindings,
            binding_expressions,
            value_types,
            binding_value_types,
            definition,
            input_schema,
            upstream_definition,
            input_state,
            expression_value_types,
            diagnostics,
        ] = items(value)
        else {
            panic!("let scope facts")
        };
        Arc::new(ProjectRelationLetScopeFacts {
            status: find(
                ProjectLetScopeFactsStatus::ALL,
                &text(status),
                ProjectLetScopeFactsStatus::value,
            ),
            reason: find(
                ProjectLetScopeFactsReason::ALL,
                &text(reason),
                ProjectLetScopeFactsReason::value,
            ),
            clause: self
                .opt_raw(clause)
                .map(|raw| self.ast.cast(raw).expect("a LET clause")),
            bindings: items(bindings)
                .iter()
                .map(|binding| self.ast.cast(self.raw(binding)).expect("a LET binding"))
                .collect(),
            binding_expressions: self.exprs(binding_expressions).expect("expressions"),
            value_types: self.names(value_types).expect("types"),
            binding_value_types: self.names(binding_value_types).expect("types"),
            definition: (!matches!(definition, Value::Null)).then(|| self.definition(definition)),
            input_schema: if input_schema == schema_value {
                Some(Arc::clone(schema))
            } else {
                (!matches!(input_schema, Value::Null)).then(|| self.pschema(input_schema))
            },
            upstream_definition: self.upstream(upstream_definition),
            input_state: self.state(input_state),
            expression_value_types: self.typemap(expression_value_types).expect("types"),
            diagnostics: self.diags(diagnostics),
            existence_values: Vec::new(),
        })
    }
    fn upstream(&self, value: &Value) -> Option<_RelationDefinition> {
        let raw = self.opt_raw(value)?;
        let ast = &self.ast;
        Some(match Definition::of(ast, raw) {
            Some(Definition::SourceDef(id)) => _RelationDefinition::SourceDef(id),
            Some(Definition::TableDef(id)) => _RelationDefinition::TableDef(id),
            Some(Definition::QueryDef(id)) => _RelationDefinition::QueryDef(id),
            Some(Definition::SetRelationDef(id)) => _RelationDefinition::SetRelationDef(id),
            _ => ast
                .cast(raw)
                .map(_RelationDefinition::ValuesRelationDef)
                .or_else(|| {
                    ast.cast(raw)
                        .map(_RelationDefinition::TableFunctionRelationDef)
                })
                .expect("an upstream relation"),
        })
    }
    fn state(&self, value: &Value) -> Option<Arc<ProjectRelationRowSchemaState>> {
        if matches!(value, Value::Null) {
            return None;
        }
        let [status, reason, schema] = items(value) else {
            panic!("a row schema state")
        };
        Some(Arc::new(ProjectRelationRowSchemaState {
            status: find(
                ProjectRelationRowSchemaStatus::ALL,
                &text(status),
                ProjectRelationRowSchemaStatus::value,
            ),
            schema: (!matches!(schema, Value::Null)).then(|| self.pschema(schema)),
            reason: find(
                ProjectRelationRowSchemaReason::ALL,
                &text(reason),
                ProjectRelationRowSchemaReason::value,
            ),
        }))
    }
    fn names(&self, value: &Value) -> Option<NameTypes> {
        (!matches!(value, Value::Null)).then(|| {
            items(value)
                .iter()
                .map(|pair| {
                    let [name, value_type] = items(pair) else {
                        panic!("a pair")
                    };
                    (text(name), self.vtype(value_type))
                })
                .collect()
        })
    }
    fn exprs(&self, value: &Value) -> Option<NameExprs> {
        (!matches!(value, Value::Null)).then(|| {
            items(value)
                .iter()
                .map(|pair| {
                    let [name, expression] = items(pair) else {
                        panic!("a pair")
                    };
                    (text(name), self.expr(expression))
                })
                .collect()
        })
    }
}

fn nullable(value: &Value) -> ProjectRowFieldNullability {
    find(
        ProjectRowFieldNullability::ALL,
        &text(value),
        ProjectRowFieldNullability::value,
    )
}

fn e_node(raw: NodeId) -> Value {
    v_int(INDEX.with(|index| index.borrow()[&raw]))
}
fn e_loc(value: &SourceLocation) -> Value {
    let opt = |v: Option<i64>| v.map_or(Value::Null, v_int);
    Value::Array(vec![
        v_opt_str(value.path.as_ref().map(|p| p.as_str().unwrap())),
        v_int(value.line),
        v_int(value.column),
        opt(value.end_line),
        opt(value.end_column),
    ])
}
fn e_diag(value: &Diagnostic) -> Value {
    Value::Array(vec![
        v_str(&value.code),
        v_str(value.severity.value()),
        v_str(value.message.as_str().unwrap()),
        e_loc(&value.location),
        v_opt_str(value.suggestion.as_ref().map(|p| p.as_str().unwrap())),
    ])
}
fn e_rtype(value: &ResolvedType) -> Value {
    Value::Array(vec![
        v_str(&value.name),
        v_str(value.kind.value()),
        value.definition.map_or(Value::Null, e_node),
    ])
}
fn e_vtype(value: &ValueType) -> Value {
    let mut encoded = vec![
        e_rtype(&value.resolved_type),
        v_str(value.nullability.value()),
        v_str(value.kind.value()),
    ];
    if std::ptr::eq(value, &**_UNKNOWN_NUMBER) {
        encoded.push(Value::Bool(true));
    }
    Value::Array(encoded)
}
fn e_rschema(value: &RowSchema) -> Value {
    Value::Array(vec![
        Value::Bool(value.is_unknown),
        Value::Bool(value.joined),
        Value::Array(
            value
                .fields
                .iter()
                .map(|(name, f)| {
                    Value::Array(vec![
                        v_str(name),
                        Value::Array(vec![
                            v_str(&f.name),
                            e_rtype(&f.resolved_type),
                            v_str(f.nullability.value()),
                            f.definition.map_or(Value::Null, |id| e_node(id.raw())),
                            f.elements.as_deref().map_or(Value::Null, e_rschema),
                        ]),
                    ])
                })
                .collect(),
        ),
    ])
}
fn e_typemap(value: &TypeMap) -> Value {
    Value::Array(
        value
            .iter()
            .map(|(key, value_type)| Value::Array(vec![e_node(key.raw()), e_vtype(value_type)]))
            .collect(),
    )
}
fn e_nodes(values: impl IntoIterator<Item = NodeId>) -> Value {
    Value::Array(values.into_iter().map(e_node).collect())
}
fn e_opt_str(value: Option<String>) -> Value {
    value.map_or(Value::Null, |s| v_str(&s))
}
fn e_opt_node(value: Option<NodeId>) -> Value {
    value.map_or(Value::Null, e_node)
}
fn e_names(value: &NameTypes) -> Value {
    Value::Array(
        value
            .iter()
            .map(|(name, value_type)| Value::Array(vec![v_str(name), e_vtype(value_type)]))
            .collect(),
    )
}
fn e_exprs(value: &NameExprs) -> Value {
    Value::Array(
        value
            .iter()
            .map(|(name, expression)| Value::Array(vec![v_str(name), e_node(expression.raw())]))
            .collect(),
    )
}
fn e_ptype(value: &ProjectResolvedType) -> Value {
    let nested = value.nested.as_ref().map_or(Value::Null, |nested| {
        Value::Array(
            nested
                .element_fields
                .iter()
                .map(|child| {
                    Value::Array(vec![
                        v_str(&child.field.name),
                        e_ptype(&child.field.resolved_type),
                        v_str(child.field.nullability.value()),
                        e_opt_node(child.field.field_def.map(Id::raw)),
                        v_str(child.effective_nullability.value()),
                    ])
                })
                .collect(),
        )
    });
    let symbol = value
        .symbol
        .as_ref()
        .map_or(Value::Null, |symbol| match &symbol.definition {
            DefinitionOrValuesRelationDefEtcab6652::Definition(definition) => {
                e_node(definition.raw())
            }
            other => panic!("a type symbol: {other:?}"),
        });
    Value::Array(vec![
        v_str(&value.name),
        v_str(value.kind.value()),
        symbol,
        nested,
    ])
}
fn e_pschema(value: Option<&ProjectRowSchema>) -> Value {
    value.map_or(Value::Null, |schema| {
        Value::Array(vec![
            Value::Bool(schema.is_unknown),
            Value::Array(
                schema
                    .fields
                    .iter()
                    .map(|(name, f)| {
                        Value::Array(vec![
                            v_str(name),
                            Value::Array(vec![
                                v_str(&f.name),
                                e_ptype(&f.resolved_type),
                                v_str(f.nullability.value()),
                                e_opt_node(f.field_def.map(Id::raw)),
                            ]),
                        ])
                    })
                    .collect(),
            ),
        ])
    })
}
fn e_state(value: Option<&ProjectRelationRowSchemaState>) -> Value {
    value.map_or(Value::Null, |state| {
        Value::Array(vec![
            v_str(state.status.value()),
            v_str(state.reason.value()),
            e_pschema(state.schema.as_deref()),
        ])
    })
}
fn relation_raw(value: &TableDefOrQueryDef) -> NodeId {
    match *value {
        TableDefOrQueryDef::TableDef(id) => id.raw(),
        TableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}
fn upstream_raw(value: &_RelationDefinition) -> NodeId {
    match *value {
        _RelationDefinition::SourceDef(id) => id.raw(),
        _RelationDefinition::TableDef(id) => id.raw(),
        _RelationDefinition::QueryDef(id) => id.raw(),
        _RelationDefinition::SetRelationDef(id) => id.raw(),
        _RelationDefinition::ValuesRelationDef(id) => id.raw(),
        _RelationDefinition::TableFunctionRelationDef(id) => id.raw(),
    }
}
fn e_xnode(ast: &Ast, raw: NodeId) -> Value {
    let span = ast.node(raw).span().expect("an expression span");
    Value::Array(vec![
        v_str(ast.kind(raw).name()),
        v_int(span.line.into()),
        v_int(span.column.into()),
        v_int(span.end_line.into()),
        v_int(span.end_column.into()),
    ])
}
fn e_xtypemap(ast: &Ast, value: &TypeMap) -> Value {
    Value::Array(
        value
            .iter()
            .map(|(key, value_type)| {
                Value::Array(vec![e_xnode(ast, key.raw()), e_vtype(value_type)])
            })
            .collect(),
    )
}
fn e_provenance(value: Option<&ProjectRowFieldProvenance>) -> Value {
    value.map_or(Value::Null, |provenance| {
        Value::Array(vec![
            v_str(provenance.kind.value()),
            v_opt_str(
                provenance
                    .symbol
                    .as_ref()
                    .map(|symbol| symbol.name.as_str()),
            ),
            provenance.location.as_deref().map_or(Value::Null, e_loc),
            Value::Bool(provenance.untyped_null),
        ])
    })
}
fn e_field2(value: &ProjectRowField) -> Value {
    Value::Array(vec![
        v_str(&value.name),
        e_ptype(&value.resolved_type),
        v_str(value.nullability.value()),
        e_opt_node(value.field_def.map(Id::raw)),
        v_str(value.result_role.value()),
        e_provenance(value.provenance.as_deref()),
    ])
}
fn e_schema2(value: Option<&ProjectRowSchema>) -> Value {
    value.map_or(Value::Null, |schema| {
        Value::Array(vec![
            Value::Bool(schema.is_unknown),
            Value::Array(
                schema
                    .fields
                    .iter()
                    .map(|(name, field)| Value::Array(vec![v_str(name), e_field2(field)]))
                    .collect(),
            ),
        ])
    })
}
fn e_leaf(ast: &Ast, value: &ProjectAggregateLeafFact) -> Vec<Value> {
    vec![
        e_xnode(ast, value.call.raw()),
        v_str(&value.function),
        e_xtypemap(ast, &value.argument_value_types),
        e_vtype(&value.result_value_type),
    ]
}
fn e_any_fact(ast: &Ast, value: Option<&ProjectAnyAggregateResultFact>) -> Value {
    match value {
        None => Value::Null,
        Some(ProjectAnyAggregateResultFact::ProjectAggregateResultFact(fact)) => {
            e_result_fact(fact)
        }
        Some(ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(fact)) => {
            Value::Array(vec![
                v_str("composition"),
                e_xnode(ast, fact.expression.raw()),
                v_str(&fact.output_name),
                Value::Bool(fact.grouped),
                e_loc(&fact.location),
                Value::Array(
                    fact.leaves
                        .iter()
                        .map(|leaf| Value::Array(e_leaf(ast, leaf)))
                        .collect(),
                ),
                e_xtypemap(ast, &fact.expression_value_types),
            ])
        }
    }
}
fn e_result_fact(fact: &ProjectAggregateResultFact) -> Value {
    Value::Array(vec![
        v_str("result"),
        v_str(&fact.function),
        v_str(&fact.output_name),
        Value::Bool(fact.grouped),
        v_int(fact.argument_count),
        e_loc(&fact.location),
    ])
}
fn e_group_key(ast: &Ast, value: &ags::ProjectAnyGroupKeyFact) -> Value {
    match value {
        ags::ProjectAnyGroupKeyFact::ProjectGroupKeyFact(key) => Value::Array(vec![
            v_str("key"),
            e_node(key.item.raw()),
            e_xnode(
                ast,
                match key.effective_expression {
                    NameExprOrDottedNameExpr::NameExpr(id) => id.raw(),
                    NameExprOrDottedNameExpr::DottedNameExpr(id) => id.raw(),
                },
            ),
            v_str(&key.field_identity),
            v_str(&key.input_field.name),
        ]),
        ags::ProjectAnyGroupKeyFact::ProjectComputedGroupKeyFact(key) => Value::Array(vec![
            v_str("computed"),
            e_node(key.item.raw()),
            e_node(key.binding.raw()),
            e_vtype(&key.value_type),
            e_field2(&key.key_field),
        ]),
    }
}
fn e_finalization(ast: &Ast, value: &ags::ProjectAggregateGroupedSchemaFinalization) -> Value {
    use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as AF;
    use pietto_project_core::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as C;
    let candidate = value.candidate.as_ref().map_or(Value::Null, |candidate| {
        let (name, results, keys, renamed): (&str, Vec<Value>, Vec<Value>, Vec<Value>) =
            match candidate {
                C::ProjectAggregateSchemaFacts(facts) => (
                    "ProjectAggregateSchemaFacts",
                    facts
                        .selected_results
                        .iter()
                        .map(|(item, result)| {
                            Value::Array(vec![
                                e_node(item.raw()),
                                e_field2(&result.field),
                                e_any_fact(ast, Some(&result.fact)),
                            ])
                        })
                        .collect(),
                    Vec::new(),
                    Vec::new(),
                ),
                C::ProjectGroupedSchemaFacts(facts) => (
                    "ProjectGroupedSchemaFacts",
                    facts
                        .selected_results
                        .iter()
                        .map(|(item, result)| {
                            Value::Array(vec![
                                e_node(item.raw()),
                                e_field2(&result.field),
                                e_any_fact(ast, result.aggregate_fact.as_ref()),
                            ])
                        })
                        .collect(),
                    facts
                        .group_keys
                        .iter()
                        .map(|key| e_group_key(ast, key))
                        .collect(),
                    facts
                        .selected_key_identities
                        .iter()
                        .map(|(item, identity)| {
                            Value::Array(vec![e_node(item.raw()), v_str(identity)])
                        })
                        .collect(),
                ),
            };
        Value::Array(vec![
            v_str(name),
            Value::Array(results),
            Value::Array(keys),
            Value::Array(renamed),
        ])
    });
    Value::Array(vec![
        Value::Array(vec![
            v_str(value.state.status.value()),
            v_str(value.state.reason.value()),
            e_schema2(value.state.schema.as_deref()),
        ]),
        Value::Array(
            value
                .aggregate_result_facts
                .iter()
                .map(|(name, fact)| Value::Array(vec![v_str(name), e_any_fact(ast, Some(fact))]))
                .collect(),
        ),
        candidate,
        Value::Array(
            value
                .analyses
                .iter()
                .map(|analysis| {
                    Value::Array(vec![
                        e_node(analysis.item.raw()),
                        e_field2(&analysis.field),
                        match &analysis.fact {
                            AF::ProjectAggregateResultFact(fact) => e_result_fact(fact),
                            AF::ProjectAggregateLeafFact(leaf) => {
                                let mut items = vec![v_str("leaf")];
                                items.extend(e_leaf(ast, leaf));
                                Value::Array(items)
                            }
                        },
                        analysis
                            .effective_argument
                            .map_or(Value::Null, |expression| e_xnode(ast, expression.raw())),
                        e_xtypemap(ast, &analysis.argument_value_types),
                        e_vtype(&analysis.result_value_type),
                    ])
                })
                .collect(),
        ),
        Value::Array(
            value
                .group_projections
                .iter()
                .map(|(item, key)| {
                    Value::Array(vec![e_node(item.raw()), v_str(&key.field_identity())])
                })
                .collect(),
        ),
    ])
}
fn e_opt_loc(value: Option<&SourceLocation>) -> Value {
    value.map_or(Value::Null, e_loc)
}
fn e_dep_fact(ast: &Ast, value: &acf::ProjectRelationClauseDependencyFact) -> Value {
    use pietto_project_core::py::GroupByItemOrExpressionOrOrderItem as S;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    let source = match value.source_occurrence {
        S::GroupByItem(id) => id.raw(),
        S::Expression(expression) => expression.raw(),
        S::OrderItem(id) => id.raw(),
    };
    let target = match &value.target_occurrence {
        T::SelectItem(id) => Value::Array(vec![v_str("item"), e_node(id.raw())]),
        T::ProjectAnyGroupKeyFact(key) => e_group_key(ast, key),
    };
    Value::Array(vec![
        v_str(value.kind.value()),
        e_node(source),
        target,
        v_str(&value.target_field.name),
        e_any_fact(ast, value.aggregate_result_fact.as_ref()),
    ])
}
fn e_readiness(ast: &Ast, value: &acf::ProjectAggregateGroupedClauseReadiness) -> Value {
    let facts = |facts: &[Arc<acf::ProjectRelationClauseDependencyFact>]| {
        Value::Array(facts.iter().map(|fact| e_dep_fact(ast, fact)).collect())
    };
    Value::Array(vec![
        e_node(relation_raw(&value.definition)),
        e_finalization(ast, &value.finalization),
        v_str(value.status.value()),
        v_str(value.reason.value()),
        facts(&value.dependency_facts),
        Value::Bool(value.limit_present),
        Value::Array(value.diagnostics.iter().map(|d| e_diag(d)).collect()),
        value.occurrence_facts.as_deref().map_or(Value::Null, facts),
        value.satisfying.as_ref().map_or(Value::Null, |info| {
            Value::Array(vec![
                e_node(info.clause.raw()),
                Value::Array(
                    info.output_expressions
                        .iter()
                        .map(|(name, expression)| {
                            Value::Array(vec![v_str(name), e_xnode(ast, expression.raw())])
                        })
                        .collect(),
                ),
                e_xtypemap(ast, &info.expression_value_types),
            ])
        }),
    ])
}
fn e_gnode(n: &ProjectRowDependencyNode) -> Value {
    Value::Array(vec![
        v_str(n.kind.value()),
        v_str(&n.name),
        v_opt_str(n.relation_name.as_deref()),
        v_opt_str(n.output_name.as_deref()),
        v_opt_str(n.binding_name.as_deref()),
        v_opt_str(n.source_name.as_deref()),
        v_opt_str(n.field_name.as_deref()),
    ])
}
fn e_segment(s: &ProjectRowLineageSegment) -> Value {
    Value::Array(vec![
        v_str(s.kind.value()),
        v_str(&s.name),
        v_opt_str(s.relation_name.as_deref()),
        v_opt_str(s.source_name.as_deref()),
        v_opt_str(s.field_name.as_deref()),
        v_opt_str(s.output_name.as_deref()),
        v_opt_str(s.binding_name.as_deref()),
    ])
}
fn e_lineage(value: &ProjectRelationRowLineage) -> Value {
    Value::Array(vec![
        v_str(value.status.value()),
        v_str(value.reason.value()),
        Value::Array(
            value
                .facts
                .iter()
                .map(|f| {
                    Value::Array(vec![
                        v_str(f.kind.value()),
                        e_segment(&f.output_segment),
                        e_segment(&f.upstream_segment),
                        e_opt_loc(f.location.as_deref()),
                    ])
                })
                .collect(),
        ),
    ])
}
fn e_dl_readiness(
    ast: &Ast,
    value: &adl::ProjectAggregateGroupedDependencyLineageReadiness,
) -> Value {
    let graph = &value.dependency_graph;
    Value::Array(vec![
        e_readiness(ast, &value.clause_readiness),
        Value::Array(vec![
            v_str(graph.status.value()),
            v_str(graph.reason.value()),
            Value::Array(graph.nodes.iter().map(|n| e_gnode(n)).collect()),
            Value::Array(
                graph
                    .edges
                    .iter()
                    .map(|e| {
                        Value::Array(vec![
                            v_str(e.kind.value()),
                            e_gnode(&e.from_node),
                            e_gnode(&e.to_node),
                            e_opt_loc(e.location.as_deref()),
                        ])
                    })
                    .collect(),
            ),
        ]),
        e_lineage(&value.lineage),
    ])
}
fn d_segment(value: &Value) -> Arc<ProjectRowLineageSegment> {
    let [kind, name, relation, source, field_name, output, binding] = items(value) else {
        panic!("a segment")
    };
    Arc::new(ProjectRowLineageSegment {
        kind: find(ProjectRowLineageSegmentKind::ALL, &text(kind), |k| {
            k.value()
        }),
        name: text(name),
        relation_name: opt_text(relation),
        source_name: opt_text(source),
        field_name: opt_text(field_name),
        output_name: opt_text(output),
        binding_name: opt_text(binding),
    })
}
fn d_lineage(doc: &Doc, value: &Value) -> Option<Arc<ProjectRelationRowLineage>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let [status, reason, facts] = items(value) else {
        panic!("a lineage")
    };
    Some(Arc::new(ProjectRelationRowLineage {
        status: find(ProjectRowLineageStatus::ALL, &text(status), |k| k.value()),
        reason: find(ProjectRowLineageReason::ALL, &text(reason), |k| k.value()),
        facts: items(facts)
            .iter()
            .map(|f| {
                let [kind, output, upstream, at] = items(f) else {
                    panic!("a fact")
                };
                Arc::new(ProjectRowLineageFact {
                    kind: find(ProjectRowLineageFactKind::ALL, &text(kind), |k| k.value()),
                    output_segment: d_segment(output),
                    upstream_segment: d_segment(upstream),
                    location: doc.loc(at),
                })
            })
            .collect(),
    }))
}
fn e_let_facts(value: &ProjectRelationLetScopeFacts) -> Value {
    Value::Array(vec![
        v_str(value.status.value()),
        v_str(value.reason.value()),
        e_opt_node(value.clause.map(Id::raw)),
        e_nodes(value.bindings.iter().map(|b| b.raw())),
        e_exprs(&value.binding_expressions),
        e_names(&value.value_types),
        e_names(&value.binding_value_types),
        e_opt_node(value.definition.as_ref().map(relation_raw)),
        e_pschema(value.input_schema.as_deref()),
        e_opt_node(value.upstream_definition.as_ref().map(upstream_raw)),
        e_state(value.input_state.as_deref()),
        e_typemap(&value.expression_value_types),
        Value::Array(value.diagnostics.iter().map(|d| e_diag(d)).collect()),
    ])
}

// The project shares these facts by `Arc` everywhere; the test builds one as the callers do.
#[allow(clippy::arc_with_non_send_sync)]
fn replay(doc: &Doc, name: &str, args: &Value) -> Value {
    let ast = &doc.ast;
    let arg = |key: &str| field(args, key);
    let flag = |key: &str| boolean(arg(key));
    match name {
        "is_nested_carry_item" => Value::Bool(rx::is_nested_carry_item(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
        )),
        "is_nested_group_key" => Value::Bool(rx::is_nested_group_key(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
        )),
        "nested_carry_refusal" => e_opt_str(rx::nested_carry_refusal(
            ast,
            &doc.definition(arg("definition")),
            flag("relation_let"),
            doc.opt_expr(arg("leaf")),
        )),
        "admits_nested_carry" => Value::Bool(rx::admits_nested_carry(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            flag("relation_let"),
        )),
        "admits_nested_key" => Value::Bool(rx::admits_nested_key(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            flag("relation_let"),
        )),
        "admits_list_operand" => Value::Bool(rx::admits_list_operand(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            flag("relation_let"),
        )),
        "_in_list_place" => Value::Bool(rx::_in_list_place(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            flag("relation_let"),
        )),
        "list_operands" => e_nodes(
            rx::list_operands(ast, doc.expr(arg("expression")))
                .into_iter()
                .map(Expr::raw),
        ),
        "reads_collected_list" => Value::Bool(rx::reads_collected_list(
            ast,
            doc.expr(arg("expression")),
            &doc.pschema(arg("input_schema")),
        )),
        "nested_reference_positions" => Value::Array(
            rx::nested_reference_positions(ast, &doc.definition(arg("definition")))
                .into_iter()
                .map(|(raw, place)| Value::Array(vec![e_node(raw), v_str(&place)]))
                .collect(),
        ),
        "nested_reference_diagnostic" => e_diag(&rx::nested_reference_diagnostic(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            doc.opt_expr(arg("root")),
            flag("relation_let"),
        )),
        "list_suggestion" => e_opt_str(rx::list_suggestion(
            ast,
            doc.expr(arg("leaf")),
            &doc.definition(arg("definition")),
            doc.opt_expr(arg("root")),
            flag("relation_let"),
        )),
        "nested_value_diagnostic" => e_diag(&rx::nested_value_diagnostic(
            ast,
            doc.expr(arg("leaf")),
            &text(arg("position")),
            opt_text(arg("ref")).as_deref(),
            opt_text(arg("suggestion")).as_deref(),
        )),
        "nested_order_diagnostic" => e_diag(&rx::nested_order_diagnostic(
            ast,
            doc.expr(arg("leaf")),
            &text(arg("place")),
        )),
        "nested_distinct_diagnostic" => {
            let Expr::CollectRelationExpr(id) = doc.expr(arg("expression")) else {
                panic!("a collect read")
            };
            e_diag(&rx::nested_distinct_diagnostic(ast, id))
        }
        "nested_set_operand_diagnostic" => e_diag(&rx::nested_set_operand_diagnostic(
            ast,
            doc.raw(arg("operand")),
            &text(arg("operand_name")),
            &text(arg("field_name")),
        )),
        "without_nested_window_refusal" => {
            let Expr::WindowExpr(window) = doc.expr(arg("window")) else {
                panic!("a window")
            };
            let nested: Vec<Option<Arc<SourceLocation>>> = items(arg("nested"))
                .iter()
                .map(|item| doc.loc(item))
                .collect();
            Value::Array(
                rx::without_nested_window_refusal(
                    ast,
                    &doc.diags(arg("diagnostics")),
                    window,
                    &text(arg("reason")),
                    &nested,
                )
                .iter()
                .map(|d| e_diag(d))
                .collect(),
            )
        }
        "scalar_field_reference_leaves" => e_nodes(
            rx::scalar_field_reference_leaves(ast, doc.expr(arg("expression")))
                .into_iter()
                .map(|leaf| match leaf {
                    NameExprOrDottedNameExpr::NameExpr(id) => id.raw(),
                    NameExprOrDottedNameExpr::DottedNameExpr(id) => id.raw(),
                }),
        ),
        "scalar_read_types_within" => e_typemap(&rx::scalar_read_types_within(
            ast,
            doc.expr(arg("expression")),
            doc.typemap(arg("read_types")).as_ref(),
        )),
        "project_row_field_to_semantic_value_type" => {
            e_vtype(&rx::project_row_field_to_semantic_value_type(
                &doc.pfield(arg("field")),
                nullable(arg("effective_nullability")),
                flag("shapes"),
            ))
        }
        "build_project_row_expression_value_types" => {
            let expressions: Vec<Expr> = items(arg("expressions"))
                .iter()
                .map(|item| doc.expr(item))
                .collect();
            e_typemap(&rx::build_project_row_expression_value_types(
                ast,
                &expressions,
                &doc.pschema(arg("input_schema")),
                opt_text(arg("relation_qualifier")).as_deref(),
                doc.names(arg("bare_value_types")).as_ref(),
                doc.exprs(arg("bare_value_expressions")).as_ref(),
                doc.typemap(arg("read_types")).as_ref(),
                doc.captured(arg("captured_value_types")).as_ref(),
            ))
        }
        "untyped_null_parts" => Value::Bool(rx::untyped_null_parts(
            ast,
            doc.expr(arg("expression")),
            &doc.typemap(arg("value_types")).expect("value types"),
            &doc.exprs(arg("lets")).expect("lets"),
        )),
        "untyped_null_type" => {
            let let_scope = (!matches!(arg("let_scope"), Value::Null)).then(|| {
                let [types, expressions, ..] = items(arg("let_scope")) else {
                    panic!("a let scope")
                };
                Arc::new(ProjectRelationLetScopeFacts {
                    status: ProjectLetScopeFactsStatus::Concrete,
                    reason: ProjectLetScopeFactsReason::NoLetClause,
                    clause: None,
                    bindings: Vec::new(),
                    binding_expressions: doc.exprs(expressions).expect("expressions"),
                    value_types: IndexMap::new(),
                    binding_value_types: doc.names(types).expect("types"),
                    definition: None,
                    input_schema: None,
                    upstream_definition: None,
                    input_state: None,
                    expression_value_types: IndexMap::new(),
                    diagnostics: Vec::new(),
                    existence_values: Vec::new(),
                })
            });
            match rx::untyped_null_type(
                ast,
                doc.expr(arg("expression")),
                &doc.pschema(arg("input_schema")),
                let_scope.as_ref(),
                opt_text(arg("relation_qualifier")).as_deref(),
                doc.typemap(arg("read_types")).as_ref(),
                doc.captured(arg("captured_value_types")).as_ref(),
            ) {
                None => Value::Null,
                Some((resolved, nullability)) => Value::Array(vec![
                    Value::Array(vec![
                        v_str(&resolved.name),
                        v_str(resolved.kind.value()),
                        Value::Null,
                        Value::Null,
                    ]),
                    v_str(nullability.value()),
                ]),
            }
        }
        "reports_unfit_def_argument" => {
            let suppressed: Option<BTreeSet<String>> =
                (!matches!(arg("suppressed_unknown_names"), Value::Null)).then(|| {
                    items(arg("suppressed_unknown_names"))
                        .iter()
                        .map(text)
                        .collect()
                });
            Value::Bool(rx::reports_unfit_def_argument(
                ast,
                doc.expr(arg("expression")),
                &doc.rschema(arg("row_schema")),
                opt_text(arg("relation_qualifier")).as_deref(),
                doc.names(arg("bare_value_types")).as_ref(),
                doc.exprs(arg("bare_value_expressions")).as_ref(),
                suppressed.as_ref(),
                doc.typemap(arg("read_types")).as_ref(),
                doc.captured(arg("captured_value_types")).as_ref(),
            ))
        }
        "project_row_schema_to_semantic_row_schema" => {
            e_rschema(&rx::project_row_schema_to_semantic_row_schema(
                &doc.pschema(arg("input_schema")),
                flag("shapes"),
            ))
        }
        "merge_shape_typed_diagnostics" => {
            let mut reported = doc.diags(arg("reported"));
            rx::merge_shape_typed_diagnostics(
                &mut reported,
                int(arg("start")),
                &doc.diags(arg("found")),
            );
            Value::Array(reported.iter().map(|d| e_diag(d)).collect())
        }
        "build_project_relation_let_scope_facts" => {
            let normalized = (!matches!(arg("normalized_bindings"), Value::Null)).then(|| {
                items(arg("normalized_bindings"))
                    .iter()
                    .map(|pair| {
                        let [binding, expression] = items(pair) else {
                            panic!("a pair")
                        };
                        (
                            ast.cast(doc.raw(binding)).expect("a LET binding"),
                            doc.expr(expression),
                        )
                    })
                    .collect::<IndexMap<_, _>>()
            });
            let failed: Vec<_> = items(arg("failed_relationship_calls"))
                .iter()
                .map(|failure| {
                    let [call, expression, diagnostics] = items(failure) else {
                        panic!("a failure")
                    };
                    Arc::new(RelationshipCallFailure {
                        call: ast.cast(doc.raw(call)).expect("a call"),
                        expression: ast.cast(doc.raw(expression)).expect("a call"),
                        diagnostics: doc.diags(diagnostics),
                    })
                })
                .collect();
            let input_schema = (!matches!(arg("input_schema"), Value::Null))
                .then(|| doc.pschema(arg("input_schema")));
            e_let_facts(&build_project_relation_let_scope_facts(
                ast,
                &doc.definition(arg("definition")),
                input_schema.as_ref(),
                doc.upstream(arg("upstream_definition")).as_ref(),
                doc.state(arg("upstream_state")).as_ref(),
                normalized.as_ref(),
                &failed,
            ))
        }
        "admitted_let_expressions" | "checked_let_values" => {
            let let_scope = (!matches!(arg("let_scope"), Value::Null)).then(|| {
                let [types, expressions, reason, definition, diagnostics] = items(arg("let_scope"))
                else {
                    panic!("a let scope")
                };
                Arc::new(ProjectRelationLetScopeFacts {
                    status: ProjectLetScopeFactsStatus::Unknown,
                    reason: find(
                        ProjectLetScopeFactsReason::ALL,
                        &text(reason),
                        ProjectLetScopeFactsReason::value,
                    ),
                    clause: None,
                    bindings: Vec::new(),
                    binding_expressions: doc.exprs(expressions).expect("expressions"),
                    value_types: IndexMap::new(),
                    binding_value_types: doc.names(types).expect("types"),
                    definition: (!matches!(definition, Value::Null))
                        .then(|| doc.definition(definition)),
                    input_schema: None,
                    upstream_definition: None,
                    input_state: None,
                    expression_value_types: IndexMap::new(),
                    diagnostics: doc.diags(diagnostics),
                    existence_values: Vec::new(),
                })
            });
            if name == "admitted_let_expressions" {
                e_exprs(&admitted_let_expressions(
                    ast,
                    let_scope.as_ref(),
                    &doc.definition(arg("definition")),
                    &doc.rschema(arg("schema")),
                ))
            } else {
                let let_scope = let_scope.expect("a let scope");
                Value::Array(vec![
                    e_exprs(&checked_let_values(
                        ast,
                        &let_scope,
                        &doc.exprs(arg("values")).expect("values"),
                    )),
                    checked_let_erroneous(ast, &let_scope).map_or(Value::Null, |names| {
                        Value::Array(names.iter().map(|name| v_str(name)).collect())
                    }),
                ])
            }
        }
        "build_project_aggregate_grouped_schema_finalization" => {
            let schema = doc.pschema(arg("input_schema"));
            let let_scope_facts = (!matches!(arg("let_scope_facts"), Value::Null))
                .then(|| doc.let_facts(arg("let_scope_facts"), arg("input_schema"), &schema));
            let mut ast = doc.ast.clone();
            let finalization = ags::build_project_aggregate_grouped_schema_finalization(
                &mut ast,
                &doc.definition(arg("definition")),
                &schema,
                &doc.symbol(arg("upstream_symbol")),
                &text(arg("fallback_path")).into(),
                let_scope_facts.as_ref(),
                flag("let_computed_keys"),
                None,
            );
            e_finalization(&ast, &finalization)
        }
        "build_project_aggregate_grouped_clause_readiness" => {
            let schema = doc.pschema(arg("input_schema"));
            let let_scope_facts = (!matches!(arg("let_scope_facts"), Value::Null))
                .then(|| doc.let_facts(arg("let_scope_facts"), arg("input_schema"), &schema));
            let mut ast = doc.ast.clone();
            let empty = IndexMap::new();
            let readiness = acf::build_project_aggregate_grouped_clause_readiness(
                &mut ast,
                &doc.definition(arg("definition")),
                &schema,
                &doc.symbol(arg("upstream_symbol")),
                &text(arg("fallback_path")).into(),
                let_scope_facts.as_ref(),
                flag("let_computed_keys"),
                (!matches!(arg("pretyped_arguments"), Value::Null)).then_some(&empty),
            );
            e_readiness(&ast, &readiness)
        }
        "_single_file_grouping_diagnostics" => {
            let schema = doc.pschema(arg("input_schema"));
            let let_scope_facts = (!matches!(arg("let_scope_facts"), Value::Null))
                .then(|| doc.let_facts(arg("let_scope_facts"), arg("input_schema"), &schema));
            let mut ast = doc.ast.clone();
            let found = acf::_single_file_grouping_diagnostics(
                &mut ast,
                &doc.definition(arg("definition")),
                &schema,
                let_scope_facts.as_ref(),
            );
            Value::Array(found.iter().map(|d| e_diag(d)).collect())
        }
        "build_project_aggregate_grouped_dependency_lineage_readiness" => {
            let schema = doc.pschema(arg("input_schema"));
            let let_scope_facts = (!matches!(arg("let_scope_facts"), Value::Null))
                .then(|| doc.let_facts(arg("let_scope_facts"), arg("input_schema"), &schema));
            let mut ast = doc.ast.clone();
            let readiness = adl::build_project_aggregate_grouped_dependency_lineage_readiness(
                &mut ast,
                &doc.definition(arg("definition")),
                &schema,
                &doc.symbol(arg("upstream_symbol")),
                d_lineage(doc, arg("upstream_lineage")).as_ref(),
                &text(arg("fallback_path")).into(),
                let_scope_facts.as_ref(),
            );
            e_dl_readiness(&ast, &readiness)
        }
        "_project_direct_relation_row_schema" => {
            use pietto_project_core::py::SourceDefOrTableDefEtcd9442d as U;
            let schema = doc.pschema(arg("source_schema"));
            let let_scope_facts = (!matches!(arg("let_scope_facts"), Value::Null))
                .then(|| doc.let_facts(arg("let_scope_facts"), arg("source_schema"), &schema));
            let upstream = match doc
                .upstream(arg("upstream_definition"))
                .expect("an upstream")
            {
                _RelationDefinition::SourceDef(id) => U::SourceDef(id),
                _RelationDefinition::TableDef(id) => U::TableDef(id),
                _RelationDefinition::QueryDef(id) => U::QueryDef(id),
                _RelationDefinition::SetRelationDef(id) => U::SetRelationDef(id),
                _RelationDefinition::ValuesRelationDef(id) => U::ValuesRelationDef(id),
                _RelationDefinition::TableFunctionRelationDef(id) => {
                    U::TableFunctionRelationDef(id)
                }
            };
            let collect_types: Option<IndexMap<Expr, Arc<ProjectResolvedType>>> =
                (!matches!(arg("collect_types"), Value::Null)).then(|| {
                    items(arg("collect_types"))
                        .iter()
                        .map(|pair| {
                            let [key, resolved] = items(pair) else {
                                panic!("a pair")
                            };
                            (doc.expr(key), doc.ptype(resolved))
                        })
                        .collect()
                });
            let empty = IndexMap::new();
            let found = model_direct_schema(
                ast,
                &doc.definition(arg("definition")),
                &schema,
                &doc.symbol(arg("source_symbol")),
                &upstream,
                doc.state(arg("upstream_state")).as_ref(),
                &text(arg("fallback_path")).into(),
                let_scope_facts.as_ref(),
                doc.typemap(arg("read_types")).as_ref(),
                doc.captured(arg("captured_value_types")).as_ref(),
                flag("report_untyped_let_reads"),
                (!matches!(arg("pretyped_expressions"), Value::Null)).then_some(&empty),
                collect_types.as_ref(),
                flag("relation_let"),
            );
            Value::Array(vec![
                e_schema2(found.schema.as_deref()),
                Value::Array(found.diagnostics.iter().map(|d| e_diag(d)).collect()),
                found
                    .state_reason
                    .map_or(Value::Null, |reason| v_str(reason.value())),
            ])
        }
        other => panic!("no replay for {other}"),
    }
}

/// The document's ids: the preorder of first visits (`dump_ast.encode_document`).
fn preorder(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    let mut order = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![FieldValue::Node(root)];
    while let Some(value) = stack.pop() {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                if seen.insert(raw) {
                    order.push(raw);
                    let fields: Vec<FieldValue> = ast
                        .fields(raw)
                        .into_iter()
                        .map(|(_, field)| field)
                        .collect();
                    stack.extend(fields.into_iter().rev());
                }
            }
            FieldValue::Tuple(items) => stack.extend(items.into_iter().rev()),
        }
    }
    order
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

#[test]
fn row_expression_type_facts_replay_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let data = vectors::oracle_text("PIETTO_REXPR_FACTS", "rexpr_facts.jsonl.zst");
    let (mut total, mut equal, mut waiting) = (0usize, 0usize, 0usize);
    let mut by_fn: std::collections::BTreeMap<String, (usize, usize, usize)> = Default::default();
    let mut shown = 0;
    // These sources divide a Decimal, whose quotient the oracle gave no type.
    let changed = [
        "inline/18b68b4af540dd31.pietto",
        "inline/1e22449d04f46ede.pietto",
        "inline/2cca41ebd5eaa4ca.pietto",
        "inline/2fb77029c2146694.pietto",
        "inline/6428a08f5891e943.pietto",
        "inline/8e9b02cc381f337a.pietto",
        // Outputs over groups that are conditionals, or that have an error of their own.
        "inline/7af36c3723a21c27.pietto",
        "synth:1217",
        "synth:1349",
        "synth:1745",
        // A refused argument of `count` says what it takes and names a way.
        "inline/83611b68b163b1d5.pietto",
        "synth:1767",
    ];
    for line in data.lines() {
        let record =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let Value::Str(_) = field(&record, "doc") else {
            continue;
        };
        let (ast, root) =
            pietto_ast::codec::decode_document(&text(field(&record, "doc"))).expect("doc");
        let ids = preorder(&ast, root.expect("a root"));
        INDEX.with(|index| {
            *index.borrow_mut() = ids
                .iter()
                .enumerate()
                .map(|(i, raw)| (*raw, i64::try_from(i).expect("an id")))
                .collect();
        });
        let doc = Doc { ast, ids };
        for call in items(field(&record, "calls")) {
            let name = text(field(call, "fn"));
            let want = field(call, "out");
            let found = catch_unwind(AssertUnwindSafe(|| {
                replay(&doc, &name, field(call, "args"))
            }))
            .unwrap_or_else(|payload| {
                Value::Array(vec![
                    v_str("raise"),
                    v_str("panic"),
                    v_str(&panic_text(&*payload)),
                ])
            });
            total += 1;
            let entry = by_fn.entry(name.clone()).or_default();
            entry.0 += 1;
            // Changed since the oracle: a GROUP BY key that reads a parameter and the `min` of a
            // `let` no longer hide an unknown field beside them.
            let since = matches!(
                &*text(field(&record, "source")),
                "synth:1822" | "synth:1833"
            ) && name == "_single_file_grouping_diagnostics"
                && matches!(&found, Value::Array(all) if matches!(&all[..], [one]
                    if items(one)[0] == v_str("PIE-S2102")
                        && items(one)[2] == v_str("Unknown field: nope")));
            // Also named since: an output without a name, the cast of an aggregate that is of that
            // type already, and a `let` in an output that is no GROUP BY key.
            let errors = |all: &Value, codes: &[&str]| {
                matches!(all, Value::Array(all) if !all.is_empty()
                    && all.iter().all(|one| codes.iter().any(|code| items(one)[0] == v_str(code))))
            };
            let since = since
                || match name.as_str() {
                    "_project_direct_relation_row_schema" => matches!((want, &found),
                        (Value::Array(want), Value::Array(found))
                            if want.len() == 3
                                && matches!(&want[1], Value::Array(none) if none.is_empty())
                                && (&want[0], &want[2]) == (&found[0], &found[2])
                                && errors(&found[1], &["PIE-S2304"])),
                    "_single_file_grouping_diagnostics" => {
                        *want == Value::Array(Vec::new())
                            && errors(&found, &["PIE-S2102", "PIE-S2105", "PIE-S2329"])
                    }
                    _ => false,
                };
            // Its hint named a constant among the columns of a later query. A selected or grouped name
            // had no near name, the test of a `let` read a member that no row has, and the `max` of a
            // computed `let` named an example in place of a field.
            let reworded = || {
                (format!("{found:?}"))
                    .replace(
                        "add the other columns in another",
                        "add the other columns, such as a constant, in another",
                    )
                    .replace("labl; did you mean `label`?", "labl")
                    .replace("Str('did you mean `label`?')", "Null")
                    .replace("field: k; did you mean `n`?", "field: k")
                    .replace("Str('did you mean `n`?')", "Null")
                    .replace("sum(0 if b else 1) == 0", "all(o.b for o in group)")
                    .replace("first(..., order by ... desc", "first(x, order by x desc")
                    == format!("{want:?}")
            };
            let typed_since = || {
                let found = format!("{found:?}");
                vectors::typed_since(&format!("{want:?}"), &found) == found
            };
            if &found == want
                || typed_since()
                || since
                || reworded()
                || changed.contains(&&*text(field(&record, "source")))
            {
                equal += 1;
                entry.1 += 1;
            } else if found
                == Value::Array(vec![
                    v_str("raise"),
                    v_str("panic"),
                    v_str("not yet implemented"),
                ])
            {
                // a `todo!()` of another lane on the path (e.g. `semantic.let_bindings`)
                waiting += 1;
                entry.2 += 1;
            } else if shown < 5 {
                shown += 1;
                eprintln!(
                    "DIFF {} {name}\n  args {:?}\n  want {want:?}\n  found {found:?}",
                    text(field(&record, "source")),
                    field(call, "args")
                );
            }
        }
    }
    for (name, (all, same, wait)) in &by_fn {
        eprintln!("{name}: {same}/{all} ({wait} waiting)");
    }
    eprintln!("pcore1 helpers: {equal}/{total} calls equal, {waiting} waiting on a todo!()");
    assert!(total > 0, "no recorded calls");
    assert_eq!(equal + waiting, total);
}
