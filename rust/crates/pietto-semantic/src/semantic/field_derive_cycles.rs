//! Mirror of `pietto.semantic.field_derive_cycles` (`src/pietto/semantic/field_derive_cycles.py`, 184 lines; Pietto 191f0eed).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Expr, FieldDef, Id, Script, ShapeDef};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

/// py: `semantic/field_derive_cycles.py:28` — report one diagnostic per
/// cyclic derived-field component.
pub fn check_field_derive_cycles(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        if let Definition::ShapeDef(shape) = *definition {
            diagnostics.extend(_check_shape(ast, shape));
        }
    }
    diagnostics
}

/// py: `semantic/field_derive_cycles.py:38` — build one shape-local
/// dependency graph and find cyclic components.
pub fn _check_shape(ast: &Ast, shape: Id<ShapeDef>) -> Vec<Arc<Diagnostic>> {
    let fields = ast.get(shape).fields();
    let mut fields_by_name: IndexMap<&str, Id<FieldDef>> = IndexMap::new();
    for field in &fields {
        fields_by_name
            .entry(&ast.get(*field).name)
            .or_insert(*field);
    }
    let derived_fields: Vec<Id<FieldDef>> = fields_by_name
        .values()
        .copied()
        .filter(|field| ast.get(*field).derive_expression.is_some())
        .collect();
    // `{field: index for index, field in enumerate(shape.fields)}`: a later
    // duplicate overwrites, as the dict comprehension does.
    let mut source_order: HashMap<Id<FieldDef>, usize> = HashMap::new();
    for (index, field) in fields.iter().enumerate() {
        source_order.insert(*field, index);
    }
    let mut dependencies: IndexMap<Id<FieldDef>, Vec<Id<FieldDef>>> = IndexMap::new();
    for field in &derived_fields {
        let expression = ast.get(*field).derive_expression.expect("a derived field");
        let mut targets = Vec::new();
        let mut seen_targets = HashSet::new();
        for name in _bare_name_references(ast, expression) {
            if let Some(&target) = fields_by_name.get(name.as_str())
                && ast.get(target).derive_expression.is_some()
                && seen_targets.insert(target)
            {
                targets.push(target);
            }
        }
        dependencies.insert(*field, targets);
    }

    let components = _strongly_connected_components(&derived_fields, &dependencies);
    let mut anchors: Vec<Id<FieldDef>> = components
        .iter()
        .filter(|component| {
            component
                .first()
                .is_some_and(|first| component.len() > 1 || dependencies[first].contains(first))
        })
        .map(|component| {
            // `min(component, key=...)`: the first of equal keys.
            *component
                .iter()
                .min_by_key(|field| source_order[*field])
                .expect("a non-empty component")
        })
        .collect();
    anchors.sort_by_key(|field| source_order[field]);
    anchors
        .into_iter()
        .map(|field| _cycle_diagnostic(ast, field))
        .collect()
}

/// py: `semantic/field_derive_cycles.py:86` — deterministic strongly
/// connected components.
pub fn _strongly_connected_components(
    fields: &[Id<FieldDef>],
    dependencies: &IndexMap<Id<FieldDef>, Vec<Id<FieldDef>>>,
) -> Vec<Vec<Id<FieldDef>>> {
    struct Tarjan<'a> {
        dependencies: &'a IndexMap<Id<FieldDef>, Vec<Id<FieldDef>>>,
        next_index: usize,
        indexes: HashMap<Id<FieldDef>, usize>,
        low_links: HashMap<Id<FieldDef>, usize>,
        stack: Vec<Id<FieldDef>>,
        on_stack: HashSet<Id<FieldDef>>,
        components: Vec<Vec<Id<FieldDef>>>,
    }

    impl Tarjan<'_> {
        fn visit(&mut self, field: Id<FieldDef>) {
            self.indexes.insert(field, self.next_index);
            self.low_links.insert(field, self.next_index);
            self.next_index += 1;
            self.stack.push(field);
            self.on_stack.insert(field);

            for &target in &self.dependencies[&field] {
                if !self.indexes.contains_key(&target) {
                    self.visit(target);
                    let low = self.low_links[&field].min(self.low_links[&target]);
                    self.low_links.insert(field, low);
                } else if self.on_stack.contains(&target) {
                    let low = self.low_links[&field].min(self.indexes[&target]);
                    self.low_links.insert(field, low);
                }
            }

            if self.low_links[&field] != self.indexes[&field] {
                return;
            }
            let mut component = Vec::new();
            loop {
                let member = self.stack.pop().expect("the field is on the stack");
                self.on_stack.remove(&member);
                component.push(member);
                if member == field {
                    break;
                }
            }
            self.components.push(component);
        }
    }

    let mut tarjan = Tarjan {
        dependencies,
        next_index: 0,
        indexes: HashMap::new(),
        low_links: HashMap::new(),
        stack: Vec::new(),
        on_stack: HashSet::new(),
        components: Vec::new(),
    };
    for &field in fields {
        if !tarjan.indexes.contains_key(&field) {
            tarjan.visit(field);
        }
    }
    tarjan.components
}

/// py: `semantic/field_derive_cycles.py:132` — bare value names, without
/// treating call targets as dependencies.
pub fn _bare_name_references(ast: &Ast, expression: Expr) -> Vec<String> {
    let mut out = Vec::new();
    bare_names(ast, expression, &mut out);
    out
}

fn bare_names(ast: &Ast, expression: Expr, out: &mut Vec<String>) {
    match expression {
        Expr::NameExpr(id) => out.push(ast.get(id).name.clone()),
        Expr::CallExpr(id) => {
            let call = ast.get(id);
            for argument in &call.arguments {
                bare_names(ast, *argument, out);
            }
            for item in &call.aggregate_order_by {
                bare_names(ast, ast.get(*item).expression, out);
            }
        }
        Expr::UnaryExpr(id) => bare_names(ast, ast.get(id).operand, out),
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            bare_names(ast, node.when_true, out);
            bare_names(ast, node.condition, out);
            bare_names(ast, node.when_false, out);
        }
        Expr::MembershipExpr(id) => {
            let node = ast.get(id);
            bare_names(ast, node.value, out);
            for option in &node.options {
                bare_names(ast, *option, out);
            }
        }
        Expr::CastExpr(id) => bare_names(ast, ast.get(id).value, out),
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            bare_names(ast, node.left, out);
            bare_names(ast, node.right, out);
        }
        Expr::ComparisonExpr(id) => {
            let node = ast.get(id);
            bare_names(ast, node.left, out);
            bare_names(ast, node.right, out);
        }
        Expr::BetweenExpr(id) => {
            let node = ast.get(id);
            bare_names(ast, node.value, out);
            bare_names(ast, node.lower, out);
            bare_names(ast, node.upper, out);
        }
        Expr::IsNullExpr(id) => bare_names(ast, ast.get(id).value, out),
        Expr::LiteralExpr(_) | Expr::DottedNameExpr(_) => {}
        other => panic!("Unsupported expression: {}", ast.kind(other.raw()).name()),
    }
}

/// py: `semantic/field_derive_cycles.py:169` — report a cyclic component at
/// its earliest field in source order.
pub fn _cycle_diagnostic(ast: &Ast, field: Id<FieldDef>) -> Arc<Diagnostic> {
    let node = ast.get(field);
    let span = &node.span;
    Arc::new(Diagnostic::new(
        "PIE-S2504",
        Severity::Error,
        format!("Derived field cycle involving {}", node.name),
        Arc::new(SourceLocation::new(
            span.path.as_deref().map(str::to_owned),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        None,
    ))
}
