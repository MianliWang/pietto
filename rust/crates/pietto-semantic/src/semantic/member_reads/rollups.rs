//! Roll up a selected model member only when its whole expression and the
//! rows of every aggregate are known. Keep the SELECT's reads in their own
//! order even when a total shares a column with an earlier output.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::semantic::window_stages::totals::{TotalNames, TotalRead};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Role {
    Whole,
    Numerator,
    Denominator,
    Input,
}

/// Only the outer quotient defines the roles. A division inside SUM is
/// part of the row expression. An explicit total changes the input scope.
fn visit(ast: &Ast, root: Expr, mut leaf: impl FnMut(Expr, Role, bool) -> bool) {
    use Role::*;
    let mut todo = vec![(root, Whole, false)];
    while let Some((value, role, total)) = todo.pop() {
        if leaf(value, role, total) {
            continue;
        }
        if role == Whole
            && let Expr::BinaryExpr(id) = value
            && ast.get(id).operator == "/"
        {
            let binary = ast.get(id);
            todo.push((binary.right, Denominator, total));
            todo.push((binary.left, Numerator, total));
            continue;
        }
        let explicit = is_total(ast, value.raw());
        let role = if role == Whole && !explicit {
            Input
        } else {
            role
        };
        let children = child_expressions(ast, value);
        todo.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, role, total || explicit)),
        );
    }
}

/// At this point all aliases have been resolved and each call has its
/// own occurrence. No divisor guards have been inserted yet.
pub(super) fn roles(ast: &Ast, value: Expr, calls: &mut [MeasureCall]) {
    visit(ast, value, |expr, role, _| {
        // Over a path, `any` and `all` are written as a test of a count.
        let (counted, tested) = match expr {
            Expr::ComparisonExpr(id) => (ast.get(id).left, true),
            _ => (expr, false),
        };
        let Expr::CallExpr(id) = counted else {
            return false;
        };
        let own =
            |call: &&mut MeasureCall| call.span == ast.get(id).span && (call.row.free || !tested);
        let Some(call) = calls.iter_mut().find(own) else {
            return false;
        };
        call.role = role;
        true
    });
}

/// A member with a total is opened before the other members. Match its
/// resolved leaves to reads by path and scope, never by branch order.
pub(super) fn selected(
    ast: &Ast,
    original: &[Id<SelectItem>],
    opened: &SelectBody,
    names: &TotalNames,
    reads: &mut [TotalRead],
) {
    for (item, expanded) in original.iter().zip(&opened.select_items) {
        let item = ast.get(*item);
        let Some(path) = parts_of(ast, item.expression.raw()) else {
            continue;
        };
        let Some(output) = item.alias.as_ref().or_else(|| path.last()) else {
            continue;
        };
        let mut parts = Vec::new();
        visit(ast, ast.get(*expanded).expression, |expr, role, total| {
            let Some(path) = parts_of(ast, expr.raw()) else {
                return false;
            };
            let name = path.join(".");
            if !names.measures.contains(&name) {
                return true;
            }
            let way = names.ways.get(&name).unwrap_or(&name);
            let mut found = reads.iter().enumerate().filter(|(_, read)| {
                read.output.as_ref() == Some(output)
                    && &read.way == way
                    && (read.relation != 0) == total
            });
            let matched = found.next().filter(|_| found.next().is_none());
            parts.push(matched.map(|(index, _)| (index, role)));
            true
        });
        if parts.iter().all(Option::is_some) {
            for (position, (index, role)) in parts.into_iter().flatten().enumerate() {
                reads[index].components.push((position, role));
            }
        }
    }
}

pub(super) struct Read {
    pub members: Members,
    pub components: Option<Vec<Component>>,
}

pub(super) struct Component {
    role: Role,
    aggregate: &'static str,
    keys: Vec<String>,
}

pub(super) fn components(
    proofs: &QueryProofs,
    query: &QueryReads,
    place: usize,
) -> Option<Vec<Component>> {
    (query.parts_of(place).into_iter())
        .flat_map(|place| &query.measures[place].calls)
        .map(|call| {
            let keys = proofs.component_keys(query, &call.binding)?;
            Some(Component {
                role: call.role,
                aggregate: call.aggregate,
                keys: keys.into_iter().cloned().collect(),
            })
        })
        .collect()
}

struct Part<'a> {
    position: usize,
    contribution: usize,
    total: bool,
    role: Role,
    component: &'a Component,
}

#[derive(Default)]
pub(super) struct Report<'a>(IndexMap<String, Option<Vec<Part<'a>>>>);

impl<'a> Report<'a> {
    pub fn add(
        &mut self,
        label: Option<&str>,
        contribution: usize,
        total: bool,
        uses: &[(usize, Role)],
        read: &'a Read,
    ) {
        let Some(label) = label.filter(|_| !uses.is_empty()) else {
            return;
        };
        let entry = self
            .0
            .entry(label.to_owned())
            .or_insert_with(|| Some(Vec::new()));
        // An incomplete read invalidates the whole output, including any
        // parts already seen in the groups or in another total.
        let Some(components) = &read.components else {
            *entry = None;
            return;
        };
        let Some(parts) = entry else { return };
        for &(position, role) in uses {
            for component in components {
                parts.push(Part {
                    position,
                    contribution,
                    total,
                    component,
                    role: if role == Role::Whole {
                        component.role
                    } else {
                        role
                    },
                });
            }
        }
    }

    pub fn document(self, exact: &HashSet<String>) -> Value {
        let mut entries = Vec::new();
        for (output, entry) in self.0 {
            use Role::*;
            let Some(mut parts) = entry else { continue };
            parts.sort_by_key(|p| p.position);
            let reason = match parts.as_slice() {
                [] => continue,
                [p] if p.role == Whole && p.total => "global_total",
                [p] if p.role == Whole && p.component.aggregate == "other" => "aggregate",
                [p] if p.role == Whole && !p.component.keys.is_empty() => "overlap",
                [p] if p.role == Whole
                    && p.component.aggregate == "sum"
                    && !exact.contains(&output) =>
                {
                    "precision"
                }
                [p] if p.role == Whole => "disjoint",
                _ if parts
                    .iter()
                    .all(|p| matches!(p.role, Numerator | Denominator)) =>
                {
                    "ratio"
                }
                _ => "expression",
            };
            let rollup = if reason == "disjoint" {
                "sum"
            } else {
                "recompute"
            };
            let component = |p: Part<'_>| {
                let role = match p.role {
                    Whole => "value",
                    Numerator => "numerator",
                    Denominator => "denominator",
                    Input => "input",
                };
                object(vec![
                    ("contribution", number(p.contribution)),
                    ("role", text(role)),
                    ("aggregate", text(p.component.aggregate)),
                    (
                        "scope",
                        text(if p.total { "global_total" } else { "group" }),
                    ),
                    ("overlap_keys", texts(p.component.keys.iter())),
                ])
            };
            entries.push(object(vec![
                ("output", text(&output)),
                ("rollup", text(rollup)),
                ("reason", text(reason)),
                (
                    "components",
                    Value::Array(parts.into_iter().map(component).collect()),
                ),
            ]));
        }
        Value::Array(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_row_proof_invalidates_the_entire_selection() {
        let group = Read {
            members: Vec::new(),
            components: Some(vec![Component {
                role: Role::Whole,
                aggregate: "sum",
                keys: Vec::new(),
            }]),
        };
        let missing = Read {
            members: Vec::new(),
            components: None,
        };
        let mut report = Report::default();
        report.add(Some("share"), 0, false, &[(0, Role::Numerator)], &group);
        report.add(Some("share"), 1, true, &[(1, Role::Denominator)], &missing);
        report.add(Some("share"), 2, false, &[(2, Role::Numerator)], &group);
        assert!(matches!(report.document(&HashSet::new()), Value::Array(rows) if rows.is_empty()));
    }
}
