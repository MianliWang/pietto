//! Mirror of `pietto._project.project_result_contract_portable` (`src/pietto/_project/project_result_contract_portable.py`, 648 lines; Pietto 191f0eed).
//!
//! Checked explicit projection of retained result facts, with no reconstruction. A
//! `ContractDocumentError` raised anywhere in the projection is the `DOCUMENT_<category>`
//! `ResultError` `export_result_contract` turns it into, so the walk maps it at the source.
//! Budget charges keep Python's evaluation order (keyword arguments left to right, then the
//! record), so the first rejection category is the same.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, LiteralValue, OrderItem, Span, TypeExpr};
use pietto_diag::errors::SourceLocation;
use pietto_emit::_project::project_scalar_meaning::{Meaning, ScalarMeaningBundle};
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_emit::py::TimestampMeaningOrUUIDMeaning as Law;
use pietto_observe::_project::project_result_contract_pure_boundary::{
    self as pure, Budget, Checked, ContractView, DocumentLimits,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef, Raised};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectNominalDeclarationIdentity,
    ProjectRowFieldProvenance, ProjectSymbol,
};
use pietto_project_core::_project::module_attribution::{
    ProjectModuleImportOccurrenceIdentity, ProjectModuleOriginPath,
    ProjectModuleReferenceOccurrenceIdentity, ProjectModuleReferenceProvenance,
};
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem;
use pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRActiveRowOutput, ProjectIRQueryBlockRelationOrdering,
};
use pietto_semantic::semantic::model::ValueType;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_project::project_result_binding::law_of;
use crate::_project::project_result_contract::{
    PiettoResultContract, Raise, ResultError, ResultField, Shape, plan_of, project_checked,
    verify_result_contract,
};

/// py: `_project/project_result_contract_portable.py:24`
pub struct ResultContractExport {
    pub contract: Arc<PiettoResultContract>,
    pub verification: Verification,
    pub view: Arc<ContractView>,
}
impl std::fmt::Debug for ResultContractExport {
    /// The dataclass repr: `contract` and `verification` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultContractExport")
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}
impl ResultContractExport {
    /// py: line 30
    pub fn canonical_bytes(&self) -> &[u8] {
        &self.view.canonical_bytes
    }
}

type Out = Result<Value, Raise>;

/// `except pure.ContractDocumentError as exc: raise ResultError("DOCUMENT_" + exc.category)`.
fn doc<T>(checked: Checked<T>) -> Result<T, Raise> {
    checked.map_err(|exc| Raise::Result(ResultError::new(&format!("DOCUMENT_{}", exc.category))))
}

/// `raise pure.ContractDocumentError(category)` from the projection.
fn reject(category: &'static str) -> Out {
    doc(pure::require(false, category)).map(|()| Value::Null)
}

fn text(value: impl Into<PyStr>) -> Value {
    Value::Str(value.into())
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn key(name: &str) -> Key {
    Key::Str(PyStr::from(name))
}

fn or_none<T>(value: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    value.map_or(Value::Null, f)
}

/// A record's items, to spread into another record (`**record`).
fn entries(record: Value) -> Vec<(Key, Value)> {
    match record {
        Value::Object(items) => items,
        _ => unreachable!("obj() builds a dict"),
    }
}

/// `record[name] = value`: replaces an existing key in place, else appends.
fn assign(record: &mut Value, name: &str, value: Value) {
    let Value::Object(items) = record else {
        unreachable!("obj() builds a dict")
    };
    let name = key(name);
    match items.iter_mut().find(|(k, _)| *k == name) {
        Some(slot) => slot.1 = value,
        None => items.push((name, value)),
    }
}

/// `semantic.<name>` read through a set the semantic result may leave `None`.
fn present<'a, T>(value: &'a Option<Arc<T>>, name: &str) -> Result<&'a Arc<T>, Raise> {
    value.as_ref().ok_or_else(|| {
        Raise::Other(Raised::new(
            "AttributeError",
            &format!("'NoneType' object has no attribute '{name}'"),
        ))
    })
}

/// `self.obj(**values)`, its keyword values evaluated in order.
macro_rules! obj {
    ($p:expr; $($k:literal => $v:expr),* $(,)?) => {{
        let pairs: Vec<(Key, Value)> = vec![$((key($k), $v)),*];
        $p.obj(pairs)
    }};
}

/// What `owner` and `let_owner` read: an occurrence or an occurrence identity.
trait OwnerFacts {
    fn facts(&self) -> (&ProjectNominalDeclarationIdentity, i64, i64, Option<i64>);
}
impl OwnerFacts for ProjectDeclarationOccurrence {
    fn facts(&self) -> (&ProjectNominalDeclarationIdentity, i64, i64, Option<i64>) {
        (
            &self.identity,
            self.module_position,
            self.declaration_position,
            self.let_position,
        )
    }
}
impl OwnerFacts for ProjectDeclarationOccurrenceIdentity {
    fn facts(&self) -> (&ProjectNominalDeclarationIdentity, i64, i64, Option<i64>) {
        (
            &self.identity,
            self.module_position,
            self.declaration_position,
            self.let_position,
        )
    }
}

/// The owner record a caller passes: `self.owner` or `self.let_owner`.
#[derive(Clone, Copy)]
enum OwnerRecord {
    Owner,
    LetOwner,
}

/// `output.occurrence` and `len(output.row_shape.fields)`.
type OutputFacts = (Arc<ProjectIROutputValueOccurrence>, usize);

fn relational_output(output: &ProjectIRRelationalRowOutput) -> OutputFacts {
    (output.occurrence(), output.row_fields().len())
}

fn active_output(output: &ProjectIRActiveRowOutput) -> OutputFacts {
    match output {
        ProjectIRActiveRowOutput::ProjectIRRelationRowOutput(output) => relational_output(
            &ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(output.clone()),
        ),
        ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(output) => {
            (output.occurrence.clone(), output.row_shape.fields.len())
        }
    }
}

/// py: `_project/project_result_contract_portable.py:34`
pub struct _Projection<'a> {
    ast: &'a Ast,
    checked: &'a ProjectSQLPlanVerification,
    plan: &'a ProjectSQLPlan,
    pub budget: Budget,
    pub types: Vec<Value>,
    pub type_keys: Vec<(i64, i64)>,
}
impl<'a> _Projection<'a> {
    /// py: line 35 (`checked.plan` is a plan once `verify_result_contract` passed)
    pub fn new(
        ast: &'a Ast,
        checked: &'a ProjectSQLPlanVerification,
        limits: DocumentLimits,
    ) -> Result<Self, Raise> {
        Ok(Self {
            ast,
            checked,
            plan: plan_of(checked)?,
            budget: Budget::new(limits),
            types: Vec::new(),
            type_keys: Vec::new(),
        })
    }
    /// py: line 41
    fn obj(&mut self, pairs: Vec<(Key, Value)>) -> Out {
        let record = Value::Object(pairs);
        doc(self.budget.value(&record, 0))?;
        let Value::Object(items) = &record else {
            unreachable!()
        };
        for (name, value) in items {
            if let Key::Str(name) = name {
                doc(self.budget.value(&Value::Str(name.clone()), 0))?;
            }
            if matches!(
                value,
                Value::Null | Value::Str(_) | Value::Int(_) | Value::Bool(_)
            ) {
                doc(self.budget.value(value, 0))?;
            }
        }
        Ok(record)
    }
    /// py: line 49 (`type(values) in (tuple, list)` holds for every Rust sequence)
    fn sequence<'s, T>(&self, values: &'s [T]) -> Result<&'s [T], Raise> {
        doc(pure::require(
            values.len() <= self.budget.limits.values,
            "LIMIT",
        ))?;
        Ok(values)
    }
    /// py: line 54, for an AST span.
    fn location(&mut self, value: &Span) -> Out {
        obj!(self;
            "path" => or_none(value.path.as_deref(), |path: &PyStr| text(path)),
            "line" => int(value.line.into()),
            "column" => int(value.column.into()),
            "end_line" => int(value.end_line.into()),
            "end_column" => int(value.end_column.into()),
        )
    }
    /// py: line 54, for a diagnostic source location.
    fn source_location(&mut self, value: Option<&SourceLocation>) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        obj!(self;
            "path" => or_none(value.path.as_ref(), |path: &PyStr| text(path)),
            "line" => int(value.line),
            "column" => int(value.column),
            "end_line" => or_none(value.end_line, int),
            "end_column" => or_none(value.end_column, int),
        )
    }
    /// py: line 65
    fn nominal(&mut self, value: &ProjectNominalDeclarationIdentity) -> Out {
        obj!(self;
            "module" => text(&value.module_path),
            "namespace" => text(value.namespace.value()),
            "kind" => text(value.declaration_kind.value()),
            "name" => text(&value.declared_name),
        )
    }
    /// py: line 73
    fn owner(&mut self, value: &dyn OwnerFacts) -> Out {
        let (identity, module_position, declaration_position, _) = value.facts();
        obj!(self;
            "identity" => self.nominal(identity)?,
            "module_position" => int(module_position),
            "declaration_position" => int(declaration_position),
        )
    }
    /// py: line 80: a collected let; only an element's records name it this way.
    fn let_owner(&mut self, value: &dyn OwnerFacts) -> Out {
        let (identity, module_position, declaration_position, let_position) = value.facts();
        obj!(self;
            "identity" => self.nominal(identity)?,
            "module_position" => int(module_position),
            "declaration_position" => int(declaration_position),
            "let_position" => or_none(let_position, int),
        )
    }
    fn owner_record(&mut self, record: OwnerRecord, value: &dyn OwnerFacts) -> Out {
        match record {
            OwnerRecord::Owner => self.owner(value),
            OwnerRecord::LetOwner => self.let_owner(value),
        }
    }
    /// py: line 89
    fn coordinate(&mut self, value: Option<&ProjectSQLPlanRef>) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        doc(self.budget.reference())?;
        obj!(self; "kind" => text(value.kind.value()), "position" => int(value.position))
    }
    /// py: line 95
    fn expression(&mut self, value: Expr, depth: usize) -> Out {
        doc(pure::require(depth <= self.budget.limits.depth, "LIMIT"))?;
        let ast = self.ast;
        let span = ast
            .node(value.raw())
            .span()
            .expect("an expression has a span");
        let span = self.location(span)?;
        let next = depth + 1;
        match value {
            Expr::LiteralExpr(id) => {
                let (kind, item) = match &ast.get(id).value {
                    LiteralValue::Int(raw) => {
                        // `str(raw)`: past 4300 digits a plain ValueError, never a category.
                        let digits = raw.repr().map_err(|exc| {
                            Raise::Other(Raised::new("ValueError", &exc.to_string()))
                        })?;
                        ("Int", text(&digits))
                    }
                    LiteralValue::Float(raw) => {
                        doc(pure::require(raw.is_finite(), "NUMBER"))?;
                        ("Float", text(pyvalue::float::hex(*raw)))
                    }
                    LiteralValue::Decimal(raw) => ("Decimal", text(raw.format_f())),
                    LiteralValue::Bool(raw) => ("Bool", Value::Bool(*raw)),
                    LiteralValue::Str(raw) => ("Text", text(&**raw)),
                    LiteralValue::None => ("Null", Value::Null),
                    LiteralValue::Date(raw) => ("Date", text(raw.isoformat())),
                    LiteralValue::DateTime(raw) => ("Timestamp", text(raw.isoformat())),
                };
                obj!(self;
                    "tag" => text("literal"),
                    "kind" => text(kind),
                    "value" => item,
                    "location" => span,
                )
            }
            Expr::NameExpr(id) => obj!(self;
                "tag" => text("name"),
                "name" => text(&ast.get(id).name),
                "location" => span,
            ),
            Expr::ParameterRefExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("parameter"),
                    "name" => text(&node.name),
                    "ordinal" => int(node.ordinal.into()),
                    "type_name" => text(&node.type_name),
                    "nullability" => text(node.nullability.value()),
                    "location" => span,
                )
            }
            Expr::DottedNameExpr(id) => {
                let mut parts = Vec::new();
                for item in self.sequence(&ast.get(id).parts)? {
                    doc(self.budget.value(&text(item), 0))?;
                    parts.push(text(item));
                }
                obj!(self;
                    "tag" => text("dotted"),
                    "parts" => Value::Array(parts),
                    "location" => span,
                )
            }
            Expr::CallExpr(id) => {
                let node = ast.get(id);
                let callee = Expr::of(ast, node.callee.raw()).expect("a callee is an expression");
                obj!(self;
                    "tag" => text("call"),
                    "callee" => self.expression(callee, next)?,
                    "arguments" => {
                        let mut arguments = Vec::new();
                        for v in self.sequence(&node.arguments)? {
                            arguments.push(self.expression(*v, next)?);
                        }
                        Value::Array(arguments)
                    },
                    "location" => span,
                )
            }
            Expr::UnaryExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("unary"),
                    "operator" => text(&node.operator),
                    "operand" => self.expression(node.operand, next)?,
                    "location" => span,
                )
            }
            Expr::ConditionalExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("conditional"),
                    "when_true" => self.expression(node.when_true, next)?,
                    "condition" => self.expression(node.condition, next)?,
                    "when_false" => self.expression(node.when_false, next)?,
                    "location" => span,
                )
            }
            Expr::MembershipExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("membership"),
                    "value" => self.expression(node.value, next)?,
                    "options" => {
                        let mut options = Vec::new();
                        for option in self.sequence(&node.options)? {
                            options.push(self.expression(*option, next)?);
                        }
                        Value::Array(options)
                    },
                    "negated" => Value::Bool(node.negated),
                    "location" => span,
                )
            }
            Expr::CastExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("cast"),
                    "value" => self.expression(node.value, next)?,
                    "target" => self.declared(Some(node.target))?,
                    "location" => span,
                )
            }
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("binary"),
                    "operator" => text(&node.operator),
                    "left" => self.expression(node.left, next)?,
                    "right" => self.expression(node.right, next)?,
                    "location" => span,
                )
            }
            Expr::ComparisonExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("comparison"),
                    "operator" => text(&node.operator),
                    "left" => self.expression(node.left, next)?,
                    "right" => self.expression(node.right, next)?,
                    "location" => span,
                )
            }
            Expr::BetweenExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("between"),
                    "value" => self.expression(node.value, next)?,
                    "lower" => self.expression(node.lower, next)?,
                    "upper" => self.expression(node.upper, next)?,
                    "location" => span,
                )
            }
            Expr::IsNullExpr(id) => {
                let node = ast.get(id);
                obj!(self;
                    "tag" => text("is_null"),
                    "value" => self.expression(node.value, next)?,
                    "negated" => Value::Bool(node.negated),
                    "location" => span,
                )
            }
            _ => reject("TAG"),
        }
    }
    /// py: line 199 (`type(value) is ast.TypeExpr` holds for every `Id<TypeExpr>`)
    fn declared(&mut self, value: Option<Id<TypeExpr>>) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        let ast = self.ast;
        let node = ast.get(value);
        obj!(self;
            "name" => text(&node.name),
            "arguments" => {
                let mut arguments = Vec::new();
                for a in self.sequence(&node.arguments)? {
                    let a = ast.get(*a);
                    let value = self.expression(a.value, 0)?;
                    arguments.push(obj!(self;
                        "name" => or_none(a.name.as_deref(), text),
                        "value" => value,
                    )?);
                }
                Value::Array(arguments)
            },
            "nullability" => text(node.nullability.value()),
            "location" => self.location(&node.span)?,
        )
    }
    /// py: line 213
    fn symbol(&mut self, value: Option<&ProjectSymbol>) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        obj!(self;
            "identity" => obj!(self;
                "module" => text(&value.path),
                "namespace" => text(value.namespace.value()),
                "kind" => text(value.kind.value()),
                "name" => text(&value.name),
            )?,
            "location" => self.source_location(Some(&value.location))?,
        )
    }
    /// py: line 226
    fn output(&mut self, (occurrence, field_count): OutputFacts, owner: OwnerRecord) -> Out {
        obj!(self;
            "kind" => text("relation_output"),
            "position" => int(occurrence.r#ref.position),
            "producer" => int(occurrence.producer.r#ref.position),
            "owner" => self.owner_record(owner, &*occurrence.producer.anchor.identity)?,
            "field_count" => int(field_count as i64),
        )
    }
    /// py: line 236
    fn import_site(&mut self, value: &ProjectModuleImportOccurrenceIdentity) -> Out {
        let b = &value.binding_identity;
        obj!(self;
            "module" => text(&b.owning_module_path),
            "namespace" => text(b.namespace.value()),
            "kind" => text(b.declaration_kind.value()),
            "local_name" => text(&b.local_binding_name),
            "target_module" => text(&value.target_module_path),
            "exported_name" => text(&value.exported_name),
            "statement" => int(value.module_statement_position),
            "item" => int(value.item_position),
        )
    }
    /// py: line 249
    fn origin(&mut self, value: &ProjectModuleOriginPath) -> Out {
        let mut hops = Vec::new();
        for hop in self.sequence(&value.hops)? {
            let facade = &hop.facade_occurrence;
            // A plain dict literal: only the record itself is charged.
            let record = Value::Object(vec![
                (key("import"), self.import_site(&hop.import_occurrence)?),
                (
                    key("facade"),
                    obj!(self;
                        "module" => text(&facade.owning_module_path),
                        "namespace" => text(facade.namespace.value()),
                        "kind" => text(facade.declaration_kind.value()),
                        "name" => text(&facade.exposed_name),
                        "statement" => int(facade.module_statement_position),
                        "item" => int(facade.item_position),
                    )?,
                ),
                (key("origin"), text(hop.facade_origin.value())),
                (key("target"), self.nominal(&hop.target_identity)?),
            ]);
            doc(self.budget.value(&record, 0))?;
            hops.push(record);
        }
        let mut result = obj!(self;
            "module" => text(&value.owning_module_path),
            "namespace" => text(value.namespace.value()),
            "kind" => text(value.declaration_kind.value()),
            "local_name" => text(&value.local_name),
            "target" => self.owner(&*value.target_occurrence)?,
            "local" => match &value.local_occurrence {
                None => Value::Null,
                Some(local) => self.owner(&**local)?,
            },
            "hops" => Value::Array(hops),
        )?;
        let import = match &value.import_occurrence {
            None => Value::Null,
            Some(import) => self.import_site(import)?,
        };
        assign(&mut result, "import", import);
        Ok(result)
    }
    /// py: line 287
    fn reference(&mut self, value: &ProjectModuleReferenceOccurrenceIdentity) -> Out {
        obj!(self;
            "owner" => self.owner(&*value.owner)?,
            "role" => text(value.role.value()),
            "position" => int(value.member_position),
        )
    }
    /// py: line 294
    fn provenance_paths(&mut self, value: &ProjectModuleReferenceProvenance) -> Out {
        obj!(self;
            "reference" => self.reference(&value.reference)?,
            "paths" => {
                let mut paths = Vec::new();
                for path in self.sequence(&value.paths)? {
                    let path = obj!(self;
                        "hops" => {
                            let mut hops = Vec::new();
                            for hop in self.sequence(&path.hops)? {
                                hops.push(obj!(self;
                                    "reference" => self.reference(&hop.reference)?,
                                    "target" => self.owner(&*hop.target)?,
                                    "origin" => self.origin(&hop.origin)?,
                                )?);
                            }
                            Value::Array(hops)
                        },
                        "builtin" => or_none(path.terminal_builtin.as_deref(), text),
                        "terminal_reference" => match &path.terminal_reference {
                            None => Value::Null,
                            Some(reference) => self.reference(reference)?,
                        },
                        "terminal_target" => match &path.terminal_target {
                            None => Value::Null,
                            Some(target) => self.owner(&**target)?,
                        },
                    )?;
                    paths.push(path);
                }
                Value::Array(paths)
            },
        )
    }
    /// py: line 319
    fn value_type(&mut self, value: &ValueType) -> Out {
        let mut nominal = Value::Null;
        if let Some(definition) = value.resolved_type.definition {
            let semantic = &self.checked.completed.semantic_result;
            let catalogs = present(&semantic.module_catalogs, "catalogs")?;
            let occurrences: Vec<_> = catalogs
                .catalogs
                .iter()
                .flat_map(|catalog| catalog.occurrences.iter())
                .filter(|o| occ_def_raw(&o.definition) == definition)
                .cloned()
                .collect();
            doc(pure::require(occurrences.len() == 1, "REFERENCE"))?;
            nominal = self.type_ref(&occurrences[0].identity)?;
        }
        obj!(self;
            "kind" => text(value.kind.value()),
            "type_kind" => text(value.resolved_type.kind.value()),
            "name" => text(&value.resolved_type.name),
            "nullability" => text(value.nullability.value()),
            "declaration" => nominal,
        )
    }
    /// py: line 339
    fn prepared_order(&mut self, item: &Arc<ProjectRelationOrderItem>) -> Out {
        let plan = self.plan;
        let keys: Vec<_> = plan
            .order_items
            .iter()
            .filter(|k| Arc::ptr_eq(&k.source, item))
            .collect();
        doc(pure::require(keys.len() == 1, "REFERENCE"))?;
        let order_key = keys[0];
        let mut uses = Vec::new();
        for reference in self.sequence(&order_key.uses)? {
            let matches: Vec<_> = plan
                .order_uses
                .iter()
                .filter(|u| Arc::ptr_eq(&u.r#ref, reference))
                .collect();
            doc(pure::require(matches.len() == 1, "REFERENCE"))?;
            let order_use = matches[0];
            uses.push(obj!(self;
                "position" => int(order_use.position),
                "expression" => self.expression(order_use.source.expression, 0)?,
                "value_type" => self.value_type(&order_use.source.value_type)?,
                "scope" => self.coordinate(Some(&order_use.scope))?,
                "ports" => {
                    let mut ports = Vec::new();
                    for v in self.sequence(&order_use.ports)? {
                        ports.push(self.coordinate(Some(v))?);
                    }
                    Value::Array(ports)
                },
                "requirement" => self.coordinate(order_use.requirement.as_deref())?,
            )?);
        }
        obj!(self;
            "order" => self.coordinate(Some(&order_key.ordering))?,
            "item" => self.coordinate(Some(&order_key.r#ref))?,
            "expression" => self.coordinate(Some(&order_key.expression))?,
            "value" => self.coordinate(Some(&order_key.value))?,
            "value_type" => self.value_type(&item.value_type)?,
            "uses" => Value::Array(uses),
        )
    }
    /// py: line 368
    fn type_ref(&mut self, identity: &ProjectNominalDeclarationIdentity) -> Out {
        let semantic = &self.checked.completed.semantic_result;
        let catalogs = present(&semantic.module_catalogs, "module_catalogs")?;
        let occurrences = catalogs.find_identity(identity);
        doc(pure::require(occurrences.len() == 1, "REFERENCE"))?;
        let occurrence = &occurrences[0];
        let type_key = (occurrence.module_position, occurrence.declaration_position);
        if !self.type_keys.contains(&type_key) {
            let position = self.types.len() as i64;
            self.type_keys.push(type_key);
            let definition = match &occurrence.definition {
                pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652::Definition(
                    definition @ (Definition::TypeDef(_) | Definition::EnumDef(_)),
                ) => *definition,
                _ => return reject("TAG"),
            };
            let ast = self.ast;
            let record = obj!(self;
                "id" => int(position),
                "owner" => self.owner(&**occurrence)?,
                "base" => match definition {
                    Definition::TypeDef(id) => self.declared(Some(ast.get(id).base))?,
                    _ => Value::Null,
                },
                "ensures" => match definition {
                    Definition::TypeDef(id) => {
                        let mut ensures = Vec::new();
                        for e in self.sequence(&ast.get(id).ensures)? {
                            ensures.push(self.expression(ast.get(*e).expression, 0)?);
                        }
                        Value::Array(ensures)
                    }
                    _ => Value::Array(Vec::new()),
                },
                "members" => match definition {
                    Definition::EnumDef(id) => Value::Array(
                        self.sequence(&ast.get(id).members)?.iter().map(text).collect(),
                    ),
                    _ => Value::Array(Vec::new()),
                },
            )?;
            self.types.push(record);
        }
        doc(self.budget.reference())?;
        let index = self
            .type_keys
            .iter()
            .position(|k| *k == type_key)
            .expect("kept above");
        obj!(self; "kind" => text("type_declaration"), "index" => int(index as i64))
    }
    /// py: line 400
    fn resolution(&mut self, declared: Option<Id<TypeExpr>>) -> Out {
        let Some(declared) = declared else {
            return Ok(Value::Null);
        };
        let semantic = self.checked.completed.semantic_result.clone();
        let environments =
            &present(&semantic.module_type_source_resolutions, "environments")?.environments;
        let resolutions: Vec<_> = environments
            .iter()
            .flat_map(|e| e.type_resolutions.iter())
            .filter(|r| r.reference.type_expr == declared)
            .collect();
        doc(pure::require(resolutions.len() <= 1, "REFERENCE"))?;
        let Some(&resolution) = resolutions.first() else {
            return Ok(Value::Null);
        };
        let mut origins = Vec::new();
        let mut relevant = vec![resolution];
        for identity in self.sequence(&resolution.alias_chain)? {
            let matches: Vec<_> = environments
                .iter()
                .flat_map(|e| e.type_resolutions.iter())
                .filter(|r| {
                    *r.reference.owner.identity == **identity
                        && r.reference.role.value() == "type_alias_base"
                })
                .collect();
            doc(pure::require(matches.len() == 1, "REFERENCE"))?;
            relevant.push(matches[0]);
        }
        for current in relevant {
            let reference = &current.reference;
            let facts = present(&semantic.module_attribution_facts, "reference_provenance")?;
            for provenance in &facts.reference_provenance {
                if *provenance.reference.owner.identity == *reference.owner.identity
                    && provenance.reference.member_position == reference.member_position
                    && provenance.reference.role.value() == reference.role.value()
                {
                    origins.push(self.provenance_paths(provenance)?);
                }
            }
        }
        obj!(self;
            "direct_kind" => text(resolution.direct_kind.value()),
            "canonical_kind" => text(resolution.canonical_kind.value()),
            "canonical_name" => text(&resolution.canonical_name),
            "aliases" => {
                let mut aliases = Vec::new();
                for i in self.sequence(&resolution.alias_chain)? {
                    aliases.push(self.type_ref(i)?);
                }
                Value::Array(aliases)
            },
            "target" => match &resolution.canonical_target_identity {
                None => Value::Null,
                Some(target) => self.type_ref(target)?,
            },
            "origins" => Value::Array(origins),
        )
    }
    /// py: line 447: the keys every leaf shares: its identity, port and output.
    fn leaf_head(&mut self, leaf: &ResultField, owner: OwnerRecord) -> Out {
        let port = &leaf.port;
        let identity = &port.identity;
        obj!(self;
            "ordinal" => int(leaf.ordinal),
            "label" => text(&leaf.label),
            "identity" => obj!(self;
                "owner" => self.owner_record(owner, &*identity.owner)?,
                "kind" => text(identity.kind.value()),
                "position" => int(identity.field_position),
                "name" => text(&identity.name),
            )?,
            "port" => obj!(self;
                "coordinate" => self.coordinate(Some(&port.r#ref))?,
                "owner" => self.coordinate(Some(&port.owner))?,
                "producer" => self.coordinate(port.producer_port.as_deref())?,
            )?,
            "output" => self.output(relational_output(&port.field.output), owner)?,
            "position" => int(port.field.field_position),
        )
    }
    /// py: line 469
    fn provenance(&mut self, value: Option<&ProjectRowFieldProvenance>) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        obj!(self;
            "kind" => text(value.kind.value()),
            "symbol" => self.symbol(value.symbol.as_deref())?,
            "location" => self.source_location(value.location.as_deref())?,
        )
    }
    /// py: line 478
    fn leaf(&mut self, leaf: &ResultField, owner: OwnerRecord) -> Out {
        let shape = match &leaf.shape {
            Shape::Nested(_) => return self.collection(leaf),
            Shape::Scalar(shape) => shape.clone(),
        };
        let evidence = leaf.port.field.evidence.clone();
        let mut pairs = entries(self.leaf_head(leaf, owner)?);
        pairs.extend(vec![
            (key("declared"), self.declared(shape.declared)?),
            (
                key("canonical"),
                obj!(self;
                    "kind" => text(shape.canonical.kind.value()),
                    "name" => text(&shape.canonical.name),
                    "symbol" => self.symbol(shape.canonical.symbol.as_deref())?,
                )?,
            ),
            (key("nullability"), text(leaf.nullability.value())),
            (
                key("declared_nullability"),
                text(evidence.nullability.value()),
            ),
            (key("role"), text(evidence.result_role.value())),
            (
                key("provenance"),
                self.provenance(leaf.provenance.as_deref())?,
            ),
            (key("type_resolution"), self.resolution(shape.declared)?),
        ]);
        let mut described = self.obj(pairs)?;
        // Keep a header ordinal distinct from a source entry ordinal.
        match &leaf.meaning {
            Some(Meaning::Clock) => assign(&mut described, "meaning", text("statement_clock")),
            Some(Meaning::Converted) => assign(&mut described, "meaning", text("zone_conversion")),
            Some(Meaning::UuidParameter(n)) => assign(
                &mut described,
                "meaning",
                text(format!("uuid_parameter:{n}")),
            ),
            Some(Meaning::Entry(entry)) => assign(&mut described, "meaning", int(entry.ordinal)),
            // Only a compiled plan has it, and this document describes the other kind.
            Some(Meaning::Computed(_)) => return reject("REFERENCE"),
            None => {}
        }
        Ok(described)
    }
    /// py: line 503: a container and its element; types are reached by the child leaves, then
    /// by the element ordering, as the closed schema walks them.
    fn collection(&mut self, leaf: &ResultField) -> Out {
        let Shape::Nested(shape) = &leaf.shape else {
            unreachable!("leaf() passes a nested leaf")
        };
        let evidence = leaf.port.field.evidence.clone();
        let head = self.leaf_head(leaf, OwnerRecord::Owner)?;
        let mut children = Vec::new();
        for f in self.sequence(&shape.fields)? {
            children.push(self.leaf(f, OwnerRecord::LetOwner)?);
        }
        let (owner, output, multiplicity, ordering) = shape.roots.project_roots()?;
        let ordering = self.ordering(ordering, OwnerRecord::LetOwner)?;
        let field_count = children.len() as i64;
        let mut pairs = entries(head);
        pairs.extend(vec![
            (key("kind"), text("collection")),
            (
                key("element"),
                obj!(self;
                    "owner" => self.let_owner(&**owner)?,
                    "output" => self.output(active_output(output), OwnerRecord::LetOwner)?,
                    "multiplicity" => text(multiplicity.value()),
                    "nullability" => text("non_null"),
                    "ordering" => ordering,
                    "field_count" => int(field_count),
                    "fields" => Value::Array(children),
                )?,
            ),
            (key("nullability"), text(leaf.nullability.value())),
            (
                key("declared_nullability"),
                text(evidence.nullability.value()),
            ),
            (key("role"), text(evidence.result_role.value())),
            (
                key("provenance"),
                self.provenance(leaf.provenance.as_deref())?,
            ),
        ]);
        self.obj(pairs)
    }
    /// py: line 529 (both `ProjectIRQueryBlockRelationOrdering` members pass the type check)
    fn ordering(
        &mut self,
        value: Option<&ProjectIRQueryBlockRelationOrdering>,
        owner_record: OwnerRecord,
    ) -> Out {
        let Some(value) = value else {
            return Ok(Value::Null);
        };
        // `item if provided else item.item`: the authored order items, in order.
        let (provided, owner, authored): (bool, _, Vec<Id<OrderItem>>) = match value {
            ProjectIRQueryBlockRelationOrdering::ProjectIRProvidedRelationOrdering(value) => {
                (true, value.evidence.owner.clone(), value.items.clone())
            }
            ProjectIRQueryBlockRelationOrdering::ProjectRelationOrdering(value) => (
                false,
                value.owner.clone(),
                value.items.iter().map(|item| item.item).collect(),
            ),
        };
        let retained: Vec<_> = self
            .plan
            .orders
            .iter()
            .filter(|o| Arc::ptr_eq(&o.source.owner, &owner))
            .map(|o| o.source.clone())
            .collect();
        doc(pure::require(retained.len() == 1, "REFERENCE"))?;
        let prepared = &retained[0];
        doc(pure::require(
            prepared.items.len() == authored.len(),
            "REFERENCE",
        ))?;
        let ast = self.ast;
        let mut keys = Vec::new();
        for (position, (authored, source)) in self
            .sequence(&authored)?
            .iter()
            .zip(&prepared.items)
            .enumerate()
        {
            doc(pure::require(source.item == *authored, "REFERENCE"))?;
            let node = ast.get(*authored);
            keys.push(obj!(self;
                "position" => int(position as i64),
                "expression" => self.expression(node.expression, 0)?,
                "authored_direction" => or_none(node.direction.as_deref(), text),
                "direction" => text(source.direction.value()),
                "nulls" => text(node.null_order().value()),
                "prepared" => self.prepared_order(source)?,
            )?);
        }
        obj!(self;
            "kind" => text(if provided { "provided" } else { "final" }),
            "owner" => self.owner_record(owner_record, &*owner)?,
            "keys" => Value::Array(keys),
        )
    }
    /// py: line 566
    fn law(&mut self, law: &Law) -> Out {
        match law {
            Law::TimestampMeaning(law) => obj!(self;
                "kind" => text("timestamp"),
                "calendar" => text(&law.calendar),
                "resolution" => text(&law.resolution),
                "timezone" => text(&law.timezone),
                "lower" => Value::Array(law.lower.iter().map(|n| int(*n)).collect()),
                "upper" => Value::Array(law.upper.iter().map(|n| int(*n)).collect()),
            ),
            Law::UUIDMeaning(law) => obj!(self;
                "kind" => text("uuid"),
                "byte_order" => text(&law.byte_order),
                "byte_width" => int(law.byte_width),
            ),
        }
    }
    /// py: line 582
    fn scalar_meaning(&mut self, bundle: &ScalarMeaningBundle) -> Out {
        let mut entries = Vec::new();
        for entry in self.sequence(&bundle.entries)? {
            let description = self.law(&entry.law)?;
            let port = &entry.source_port;
            // A plan-path entry (the source port's `Deref` already refuses a compiled one).
            let pietto_emit::_project::project_scalar_meaning::Declared::TypeExpr(declared) =
                entry.declared
            else {
                panic!("AttributeError: a compiled meaning entry has no TypeExpr")
            };
            entries.push(obj!(self;
                "ordinal" => int(entry.ordinal),
                "port" => self.coordinate(Some(&port.r#ref))?,
                "output" => self.output(relational_output(&port.field.output), OwnerRecord::Owner)?,
                "position" => int(port.field.field_position),
                "declared" => self.declared(Some(declared))?,
                "canonical" => obj!(self;
                    "kind" => text(entry.canonical.kind.value()),
                    "name" => text(&entry.canonical.name),
                    "symbol" => self.symbol(entry.canonical.symbol.as_deref())?,
                )?,
                "type_resolution" => self.resolution(Some(declared))?,
                "law" => description,
            )?);
        }
        obj!(self;
            "format" => text("pietto.scalar-meaning.v1"),
            "sources" => Value::Array(entries),
        )
    }
    /// py: line 605
    pub fn document(&mut self, contract: &PiettoResultContract) -> Out {
        let fields = &contract.shape.fields;
        let nested: Vec<_> = fields
            .iter()
            .filter_map(|f| match &f.shape {
                Shape::Nested(shape) => Some(shape.clone()),
                Shape::Scalar(_) => None,
            })
            .collect();
        // One budget for top-level and child leaves, as the closed schema counts.
        let total = fields.len() + nested.iter().map(|shape| shape.fields.len()).sum::<usize>();
        doc(pure::require(total <= self.budget.limits.fields, "LIMIT"))?;
        let mut leaves = Vec::new();
        for f in self.sequence(fields)? {
            leaves.push(self.leaf(f, OwnerRecord::Owner)?);
        }
        let field_count = leaves.len() as i64;
        let (owner, output, multiplicity, ordering) = contract.roots.project_roots()?;
        let mut document = obj!(self;
            "format" => text(if nested.is_empty() { pure::FORMAT } else { pure::FORMAT_V2 }),
            "owner" => self.owner(&**owner)?,
            "output" => self.output(active_output(output), OwnerRecord::Owner)?,
            "field_count" => int(field_count),
            "fields" => Value::Array(leaves),
            // `self.types` itself: types reached after this point land in it too (set below).
            "types" => Value::Array(Vec::new()),
            "multiplicity" => text(multiplicity.value()),
            "ordering" => self.ordering(ordering, OwnerRecord::Owner)?,
        )?;
        if let Some(bundle) = &contract.scalar_meaning {
            let meaning = self.scalar_meaning(bundle)?;
            assign(&mut document, "scalar_meaning", meaning);
        }
        // One meaning, one encoding: each law only while a leaf reads it.
        for (name, meaning) in [
            ("statement_clock", Meaning::Clock),
            ("zone_conversion", Meaning::Converted),
        ] {
            let reads =
                |leaf: &ResultField| leaf.meaning.as_ref().is_some_and(|m| m.same(&meaning));
            let read = fields.iter().any(|f| match &f.shape {
                Shape::Nested(shape) => shape.fields.iter().any(|leaf| reads(leaf)),
                Shape::Scalar(_) => reads(f),
            });
            if read {
                let law = self.law(&law_of(&meaning))?;
                assign(&mut document, name, law);
            }
        }
        assign(
            &mut document,
            "types",
            Value::Array(std::mem::take(&mut self.types)),
        );
        Ok(document)
    }
}

/// py: `_project/project_result_contract_portable.py:634`: a prior PASS never substitutes for
/// checking the supplied live root now.
pub fn export_result_contract(
    ast: &Ast,
    contract: &Arc<PiettoResultContract>,
    verification: &Verification,
    limits: DocumentLimits,
) -> Result<ResultContractExport, Raise> {
    match verify_result_contract(ast, contract, verification) {
        Ok(()) => {}
        Err(exc @ Raise::Result(_)) => return Err(exc),
        Err(exc)
            if exc.is_value_error()
                || matches!(&exc, Raise::Other(raised)
                    if ["TypeError", "AttributeError", "IndexError"].contains(&raised.class)) =>
        {
            return Err(Raise::Result(ResultError::new("ROOT")));
        }
        Err(exc) => return Err(exc),
    }
    let checked = project_checked(verification)?;
    let document = _Projection::new(ast, checked, limits)?.document(contract)?;
    let canonical = doc(pure::encode_document(&document, limits))?;
    let view = doc(pure::decode_contract(&canonical, limits))?;
    Ok(ResultContractExport {
        contract: contract.clone(),
        verification: verification.clone(),
        view: Arc::new(view),
    })
}
