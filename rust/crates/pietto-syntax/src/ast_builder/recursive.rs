//! A recursive let denotes a finite relation. Preserve the author's CST,
//! including every edge, and lower to typed VALUES or ordered local
//! relations. Only a table's fixed point needs a recursive set operator.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Budget {
    rows: usize,
    layers: usize,
}

type Vertex = Option<i64>;

#[derive(Clone, Copy)]
struct Row {
    vertex: Vertex,
    depth: usize,
    at: u32,
}

struct Field {
    at: u32,
    source: String,
    name: String,
}

impl B<'_, '_> {
    pub(super) fn recursive_lets(&mut self, intro: u32, body: u32, out: &mut Vec<J>) -> BR<()> {
        let name = self.text(self.required(intro, RULE_identifier)?);
        let quantifier = self.required(body, RULE_setQuantifier)?;
        let depth = match (self.t(quantifier, ALL), self.t(body, NUMBER)) {
            (None, None) => None,
            (None, Some(k)) => {
                return Err(self.err(
                    "Recursive UNION DISTINCT runs to a fixed point. Omit LIMIT.",
                    k,
                ));
            }
            (Some(k), None) => {
                return Err(self.err("Recursive UNION ALL needs an explicit depth limit.", k));
            }
            (Some(_), Some(k)) => {
                let limit = match self.decode_number(k)? {
                    J::Int(n) => n
                        .decimal_unlimited()
                        .parse::<usize>()
                        .ok()
                        .filter(|&n| n <= 256),
                    _ => None,
                };
                Some(
                    limit
                        .ok_or_else(|| self.err("Use an integer depth limit from 0 to 256.", k))?,
                )
            }
        };
        let anchors = self.graph_inputs(body, RULE_recursiveAnchor)?;
        let steps = self.graph_inputs(body, RULE_recursiveStep)?;
        let result = if anchors
            .iter()
            .chain(&steps)
            .any(|&v| self.r(v, RULE_identifier).is_some())
        {
            let ([a], [src, dst]) = (&anchors[..], &steps[..]) else {
                return Err(self.graph_error(
                    body,
                    "Use one anchor column and one step with two columns of the same source.",
                ));
            };
            if depth.is_some_and(|n| n > 8) {
                return Err(
                    self.graph_error(body, "A recursive source walk supports at most 8 steps.")
                );
            }
            let anchor = self.graph_field(*a)?;
            let from = self.graph_field(*src)?;
            let to = self.graph_field(*dst)?;
            if from.source != to.source {
                return Err(
                    self.graph_error(*dst, "Both step columns must belong to the same source.")
                );
            }
            match depth {
                Some(limit) => self.physical_walk(body, limit, [anchor, from, to], out)?,
                None => self.reachable(body, [anchor, from, to], out)?,
            }
        } else {
            let rows = self.walk(&anchors, &steps, depth)?;
            self.literal_walk(body, rows, depth.is_some(), out)?
        };
        out.push(Self::graph_let(self.span(intro), name, result));
        Ok(())
    }

    fn graph_error(&self, at: u32, message: &str) -> BuildError {
        self.err(message, self.c.n(at).start)
    }

    fn graph_inputs(&self, body: u32, rule: u16) -> BR<Vec<u32>> {
        let clauses = self.rs(body, rule);
        if let Some(&excess) = clauses.get(4096) {
            return Err(self.graph_error(
                excess,
                "A recursive graph accepts at most 4096 anchors and 4096 steps.",
            ));
        }
        let mut values = Vec::new();
        for &clause in &clauses {
            let inputs = self.rs(clause, RULE_recursiveValue);
            if inputs.is_empty() && clauses.len() != 1 {
                return Err(self.graph_error(clause, "An empty anchor or step must stand alone."));
            }
            values.extend(inputs);
        }
        Ok(values)
    }

    fn vertex(&self, at: u32) -> BR<Vertex> {
        if self.t(at, NONE).is_some() {
            return Ok(None);
        }
        let err = || {
            self.graph_error(
                at,
                "A graph vertex must be a signed 64-bit integer or None.",
            )
        };
        let k = self.t(at, NUMBER).ok_or_else(err)?;
        let J::Int(number) = self.decode_number(k)? else {
            return Err(err());
        };
        let mut digits = number.decimal_unlimited();
        if self.t(at, MINUS).is_some() {
            digits.insert(0, '-');
        }
        digits.parse().map(Some).map_err(|_| err())
    }

    fn walk(&mut self, anchors: &[u32], steps: &[u32], limit: Option<usize>) -> BR<Vec<Row>> {
        let mut edges: BTreeMap<i64, Vec<(Vertex, u32)>> = BTreeMap::new();
        let (pairs, tail) = steps.as_chunks::<2>();
        if let Some(&at) = tail.first() {
            return Err(self.graph_error(at, "A step must supply both endpoints."));
        }
        for &[start, end] in pairs {
            // Validate even unreachable edges. NULL can be a destination
            // but equality with a NULL source never matches.
            let (src, dst) = (self.vertex(start)?, self.vertex(end)?);
            if let Some(src) = src {
                edges.entry(src).or_default().push((dst, end));
            }
        }
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        let mut add = |b: &mut Self, rows: &mut Vec<Row>, row: Row| -> BR<()> {
            if limit.is_none() && !seen.insert(row.vertex) {
                return Ok(());
            }
            if rows.len() >= 1000 || b.recursive_budget.rows >= 4096 {
                return Err(b.graph_error(
                    row.at,
                    "Recursive expansion exceeds 1000 rows per graph or 4096 rows per file.",
                ));
            }
            b.recursive_budget.rows += 1;
            rows.push(row);
            Ok(())
        };
        for &at in anchors {
            let vertex = self.vertex(at)?;
            add(
                self,
                &mut rows,
                Row {
                    vertex,
                    depth: 0,
                    at,
                },
            )?;
        }
        // Each occurrence of a UNION ALL row expands independently. With
        // DISTINCT, first discovery enqueues a vertex at most once.
        let mut cursor = 0;
        while let Some(&Row { vertex, depth, .. }) = rows.get(cursor) {
            cursor += 1;
            if Some(depth) == limit {
                break;
            }
            if let Some(next) = vertex.and_then(|v| edges.get(&v)) {
                for &(vertex, at) in next {
                    add(
                        self,
                        &mut rows,
                        Row {
                            vertex,
                            depth: depth + 1,
                            at,
                        },
                    )?;
                }
            }
        }
        Ok(rows)
    }

    // A row can appear more than once at the same source location. Use the
    // builder's occurrence namespace, shared with copied expression nodes.
    fn graph_span(&mut self, at: u32) -> J {
        let saved = self.occurrence;
        self.copies += 1;
        self.occurrence = self.copies;
        let span = self.span(at);
        self.occurrence = saved;
        span
    }

    fn graph_let(span: J, name: String, body: J) -> J {
        obj(
            "LetRelationDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("captures", J::Arr(vec![])),
                ("body", body),
            ],
        )
    }

    fn graph_layer(&mut self, body: u32, at: u32, relation: J, out: &mut Vec<J>) -> BR<String> {
        if self.recursive_budget.layers >= 64 {
            return Err(self.graph_error(
                body,
                "Recursive expansion exceeds 64 internal relations per file.",
            ));
        }
        self.recursive_budget.layers += 1;
        // '$' cannot occur in an authored name. A distinct local symbol for
        // each layer prevents capture by another declaration or import.
        let name = format!("$walk${}", self.recursive_budget.layers);
        out.push(Self::graph_let(self.graph_span(at), name.clone(), relation));
        Ok(name)
    }

    fn graph_literal(&mut self, at: u32, value: J) -> J {
        obj(
            "LiteralExpr",
            vec![("span", self.graph_span(at)), ("value", value)],
        )
    }

    fn literal_walk(
        &mut self,
        body: u32,
        mut rows: Vec<Row>,
        depth: bool,
        out: &mut Vec<J>,
    ) -> BR<J> {
        let names = if depth {
            &["vertex", "depth"][..]
        } else {
            &["vertex"][..]
        };
        let columns = names
            .iter()
            .map(|&name| {
                let nullability = if name == "vertex" {
                    J::s("nullable")
                } else {
                    self.nullability(None)
                };
                let ty = obj(
                    "TypeExpr",
                    vec![
                        ("span", self.graph_span(body)),
                        ("name", J::s("Int")),
                        ("arguments", J::Arr(vec![])),
                        ("nullability", nullability),
                    ],
                );
                obj(
                    "ValuesColumn",
                    vec![
                        ("span", self.graph_span(body)),
                        ("name", J::s(name)),
                        ("type", ty),
                    ],
                )
            })
            .collect();
        let empty = rows.is_empty();
        if empty {
            // The staged SQLite and DuckDB paths require a nonempty VALUES
            // input. The explicit false filter below discards the placeholder.
            rows.push(Row {
                vertex: None,
                depth: 0,
                at: body,
            });
        }
        let rows = rows
            .into_iter()
            .map(|r| {
                let mut cells = vec![self.graph_literal(r.at, r.vertex.map_or(J::Null, J::int))];
                if depth {
                    cells.push(self.graph_literal(r.at, J::int(r.depth)));
                }
                obj(
                    "ValuesRow",
                    vec![("span", self.graph_span(r.at)), ("values", J::Arr(cells))],
                )
            })
            .collect();
        let values = obj(
            "ValuesBody",
            vec![
                ("span", self.graph_span(body)),
                ("columns", J::Arr(columns)),
                ("rows", J::Arr(rows)),
            ],
        );
        if !empty {
            return Ok(values);
        }
        let name = self.graph_layer(body, body, values, out)?;
        let items = names
            .iter()
            .map(|&field| {
                let read = self.graph_read(body, &name, field);
                self.graph_item(body, field, read)
            })
            .collect();
        Ok(self.graph_select(body, &name, items, vec![], true, false))
    }

    // Only direct Int fields of an explicitly shaped source are eligible.
    // This check is deliberately syntactic. The normal binder and target
    // contract still have to resolve and validate every generated read.
    fn graph_field(&self, at: u32) -> BR<Field> {
        let error = || {
            self.graph_error(at, "Use a direct Int or Int | None column of a source and shape declared in this file.")
        };
        let source = self.text(self.r(at, RULE_identifier).ok_or_else(error)?);
        let name = self.text(self.r(at, RULE_fieldName).ok_or_else(error)?);
        let definition = |kind, symbol: &str| {
            let mut candidates = self.c.nodes.iter().enumerate().filter_map(|(index, node)| {
                if node.rule != kind {
                    return None;
                }
                let n = index as u32;
                let id = self.r(n, RULE_identifier)?;
                (self.text(id) == symbol).then_some(n)
            });
            let n = candidates.next()?;
            candidates.next().is_none().then_some(n)
        };
        let table = definition(RULE_sourceDefinition, &source).ok_or_else(error)?;
        let ids = self.rs(table, RULE_identifier);
        let shape = self.text(*ids.get(1).ok_or_else(error)?);
        let shape = definition(RULE_shapeDefinition, &shape).ok_or_else(error)?;
        let body = self.r(shape, RULE_shapeBody).ok_or_else(error)?;
        let mut fields = self
            .rs(body, RULE_shapeItem)
            .into_iter()
            .filter_map(|item| self.r(item, RULE_fieldDefinition))
            .filter(|&field| {
                self.r(field, RULE_fieldName)
                    .is_some_and(|n| self.text(n) == name)
            });
        let field = fields.next().ok_or_else(error)?;
        let ty = self
            .r(field, RULE_typeExpression)
            .and_then(|n| self.r(n, RULE_typeReference))
            .ok_or_else(error)?;
        if fields.next().is_some()
            || self.r(field, RULE_fieldDeriveClause).is_some()
            || self.text(ty) != "Int"
        {
            return Err(error());
        }
        Ok(Field { at, source, name })
    }

    fn graph_read(&mut self, at: u32, table: &str, name: &str) -> J {
        let span = self.graph_span(at);
        Self::read(span, table, name)
    }

    fn read(span: J, table: &str, name: &str) -> J {
        let parts = J::Arr(vec![J::s(table), J::s(name)]);
        obj("DottedNameExpr", vec![("span", span), ("parts", parts)])
    }

    /// The read of `field` that the author wrote, in the first layer that has it; a copy of it in
    /// the others.
    fn field_read(&mut self, field: &Field, first: bool) -> J {
        let span = match first {
            true => self.span(field.at),
            false => self.graph_span(field.at),
        };
        Self::read(span, &field.source, &field.name)
    }

    fn graph_item(&mut self, at: u32, name: &str, expression: J) -> J {
        obj(
            "SelectItem",
            vec![
                ("span", self.graph_span(at)),
                ("alias", J::s(name)),
                ("expression", expression),
            ],
        )
    }

    fn graph_select(
        &mut self,
        at: u32,
        input: &str,
        items: Vec<J>,
        joins: Vec<J>,
        empty: bool,
        distinct: bool,
    ) -> J {
        let from = obj(
            "FromClause",
            vec![
                ("span", self.graph_span(at)),
                ("source_name", J::s(input)),
                ("binding_name", J::Null),
            ],
        );
        let filter = if empty {
            obj(
                "WhereClause",
                vec![
                    ("span", self.graph_span(at)),
                    ("expression", self.graph_literal(at, J::Bool(false))),
                ],
            )
        } else {
            J::Null
        };
        let distinct = if distinct {
            obj("DistinctClause", vec![("span", self.graph_span(at))])
        } else {
            J::Null
        };
        obj(
            "SelectBody",
            vec![
                ("span", self.graph_span(at)),
                ("from_clause", from),
                ("where_clause", filter),
                ("group_by_clause", J::Null),
                ("select_items", J::Arr(items)),
                ("order_by_clause", J::Null),
                ("limit_clause", J::Null),
                ("satisfying_clause", J::Null),
                ("qualify_clause", J::Null),
                ("let_clause", J::Null),
                ("named_windows", J::Arr(vec![])),
                ("join_clauses", J::Arr(joins)),
                ("distinct_clause", distinct),
                ("naming_declarations", J::Arr(vec![])),
                ("join_filters", J::Arr(vec![])),
            ],
        )
    }

    fn graph_join(&mut self, previous: &str, from: &Field, first: bool) -> J {
        let at = from.at;
        let test = obj(
            "ComparisonExpr",
            vec![
                ("span", self.graph_span(at)),
                ("left", self.graph_read(at, previous, "vertex")),
                ("operator", J::s("==")),
                ("right", self.field_read(from, first)),
            ],
        );
        let on = obj(
            "JoinOnClause",
            vec![("span", self.graph_span(at)), ("expression", test)],
        );
        obj(
            "JoinClause",
            vec![
                ("span", self.graph_span(at)),
                ("kind", J::s("inner")),
                ("target_relation_name", J::s(&from.source)),
                ("target_binding_name", J::s(&from.source)),
                ("source_binding_name", J::Null),
                ("traversal_steps", J::Arr(vec![])),
                ("on_clause", on),
                ("target_binding_span", self.graph_span(at)),
                ("uses_named_input", J::Bool(true)),
                ("asof", J::Bool(false)),
            ],
        )
    }

    // The second column is an input key only. Each iteration consumes the
    // edge key in an equality and resets it to NULL, so UNION compares just
    // the vertex. No path or depth can keep a cycle alive. The last projection
    // also keeps downstream readers away from the recursive working table.
    fn reachable(&mut self, body: u32, [anchor, from, to]: [Field; 3], out: &mut Vec<J>) -> BR<J> {
        let mut operands = Vec::new();
        for (field, edge) in [(&anchor, None), (&to, Some(&from))] {
            let vertex = self.field_read(field, true);
            let (at, key) = match edge {
                Some(key) => (key.at, self.field_read(key, true)),
                None => (field.at, self.graph_literal(field.at, J::Null)),
            };
            let items = vec![
                self.graph_item(field.at, "vertex", vertex),
                self.graph_item(at, "edge_key", key),
            ];
            let input = self.graph_select(field.at, &field.source, items, vec![], false, false);
            let name = self.graph_layer(body, field.at, input, out)?;
            operands.push(obj(
                "SetOperand",
                vec![
                    ("span", self.graph_span(field.at)),
                    ("relation_name", J::s(&name)),
                ],
            ));
        }
        let union = self.graph_union(body, operands, "recursive_union", "distinct")?;
        let name = self.graph_layer(body, body, union, out)?;
        let read = self.graph_read(body, &name, "vertex");
        let vertex = self.graph_item(body, "vertex", read);
        Ok(self.graph_select(body, &name, vec![vertex], vec![], false, true))
    }

    // One layer references its predecessor exactly once. A final UNION ALL
    // retains repeated paths and uses only nonrecursive, checked relations.
    fn physical_walk(
        &mut self,
        body: u32,
        limit: usize,
        [anchor, from, to]: [Field; 3],
        out: &mut Vec<J>,
    ) -> BR<J> {
        let mut operands = Vec::new();
        let mut previous = anchor.source.clone();
        for depth in 0..=limit.max(1) {
            let field = if depth == 0 { &anchor } else { &to };
            let at = field.at;
            let read = self.field_read(field, depth <= 1);
            let number = self.graph_literal(at, J::int(depth));
            let items = vec![
                self.graph_item(at, "vertex", read),
                self.graph_item(at, "depth", number),
            ];
            let joins = if depth == 0 {
                vec![]
            } else {
                vec![self.graph_join(&previous, &from, depth == 1)]
            };
            // Even a zero-step request must bind the declared edge source.
            let relation = self.graph_select(at, &previous, items, joins, depth > limit, false);
            previous = self.graph_layer(body, at, relation, out)?;
            operands.push(obj(
                "SetOperand",
                vec![
                    ("span", self.graph_span(at)),
                    ("relation_name", J::s(&previous)),
                ],
            ));
        }
        self.graph_union(body, operands, "union", "all")
    }

    fn graph_union(&self, body: u32, operands: Vec<J>, kind: &str, mode: &str) -> BR<J> {
        let quantifier = self.required(body, RULE_setQuantifier)?;
        let key = self.token(body, UNION)?;
        let token = self.c.tk(key);
        let operator_span = self.span_j(token.line, token.col + 1, self.end_position(key), 0);
        Ok(obj(
            "SetOperationBody",
            vec![
                ("span", self.span(body)),
                ("kind", J::s(kind)),
                ("operator_span", operator_span),
                ("quantifier", J::s(mode)),
                ("quantifier_span", self.span(quantifier)),
                ("operands", J::Arr(operands)),
            ],
        ))
    }
}

#[cfg(test)]
mod tests;
