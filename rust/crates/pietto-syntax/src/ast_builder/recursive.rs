//! A recursive let denotes a finite relation. Preserve the author's CST,
//! including every edge, and lower to typed VALUES or ordered local
//! relations. Only a table's fixed point needs a recursive set operator.
use super::*;
use pietto_ast::syntax_admission::{MAX_VERTEX_COMPONENTS, WALK_PREFIX};

#[derive(Default)]
pub(super) struct Budget {
    rows: usize,
    layers: usize,
    text_bytes: usize,
}

mod literals;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Visits,
    Paths,
    Distances,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Component {
    Int,
    Text,
}

impl Component {
    fn name(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Text => "Text",
        }
    }
}

fn column(base: &str, width: usize, pos: usize) -> String {
    if width == 1 {
        base.to_owned()
    } else {
        format!("{base}_{}", pos + 1)
    }
}

enum Projection {
    Rows,
    Distinct,
    Group(Vec<J>),
}

struct Field {
    at: u32,
    source: String,
    name: String,
    kind: Component,
}

struct Endpoint {
    at: u32,
    source: String,
    fields: Vec<Field>,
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
        let output = match self.r(body, RULE_identifier) {
            None => Output::Visits,
            Some(n) => match self.text(n).as_str() {
                "paths" if depth.is_some_and(|limit| limit <= 12) => Output::Paths,
                "paths" => {
                    return Err(
                        self.graph_error(n, "Paths need UNION ALL with a limit from 0 to 12.")
                    );
                }
                "distances" => Output::Distances,
                _ => return Err(self.graph_error(n, "Use `as paths` or `as distances`.")),
            },
        };
        let anchors = self.graph_inputs(body, RULE_recursiveAnchor)?;
        let steps = self.graph_inputs(body, RULE_recursiveStep)?;
        let mut width = None;
        let mut physical = false;
        for &endpoint in anchors.iter().chain(&steps) {
            let fields = self.rs(endpoint, RULE_recursiveValue);
            if fields.is_empty()
                || fields.len() > MAX_VERTEX_COMPONENTS
                || width.is_some_and(|w| w != fields.len())
            {
                return Err(self.graph_error(
                    endpoint,
                    "Use one to four components and the same width for every vertex.",
                ));
            }
            width = Some(fields.len());
            physical |= fields.iter().any(|&v| self.r(v, RULE_identifier).is_some());
        }
        let result = if physical {
            let ([a], [src, dst]) = (&anchors[..], &steps[..]) else {
                return Err(self.graph_error(
                    body,
                    "Use one anchor and one step with both endpoints from the same source.",
                ));
            };
            if depth.is_some_and(|n| n > 12) {
                return Err(
                    self.graph_error(body, "A bounded source walk supports at most 12 steps.")
                );
            }
            let anchor = self.graph_endpoint(*a)?;
            let from = self.graph_endpoint(*src)?;
            // Every step query reads both endpoints. Its container must span
            // both, while individual reads retain their own field locations.
            let to = Endpoint {
                at: self.required(body, RULE_recursiveStep)?,
                ..self.graph_endpoint(*dst)?
            };
            if from.source != to.source {
                return Err(
                    self.graph_error(*dst, "Both step endpoints must belong to the same source.")
                );
            }
            for field in [&from, &to] {
                for (start, other) in anchor.fields.iter().zip(&field.fields) {
                    if start.kind != other.kind {
                        return Err(self.graph_error(
                            other.at,
                            "Use matching Int or Text types in each vertex position.",
                        ));
                    }
                }
            }
            let endpoints = [anchor, from, to];
            match depth {
                Some(limit) => self.physical_walk(body, limit, endpoints, output, out)?,
                None => self.reachable(body, endpoints, output == Output::Distances, out)?,
            }
        } else {
            self.literal_graph(
                body,
                (&anchors, &steps),
                width.unwrap_or(1),
                depth,
                output,
                out,
            )?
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
            let inputs = self.rs(clause, RULE_recursiveVertex);
            if inputs.is_empty() && clauses.len() != 1 {
                return Err(self.graph_error(clause, "An empty anchor or step must stand alone."));
            }
            values.extend(inputs);
        }
        Ok(values)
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
        let name = format!("{WALK_PREFIX}{}", self.recursive_budget.layers);
        out.push(Self::graph_let(self.graph_span(at), name.clone(), relation));
        Ok(name)
    }

    fn graph_literal(&mut self, at: u32, value: J) -> J {
        obj(
            "LiteralExpr",
            vec![("span", self.graph_span(at)), ("value", value)],
        )
    }

    fn graph_endpoint(&self, at: u32) -> BR<Endpoint> {
        let fields = self
            .rs(at, RULE_recursiveValue)
            .into_iter()
            .map(|n| self.graph_field(n))
            .collect::<BR<Vec<_>>>()?;
        let first = fields.first().ok_or_else(|| self.incomplete(at))?;
        if let Some(field) = fields.iter().find(|field| field.source != first.source) {
            return Err(self.graph_error(
                field.at,
                "All components of a vertex must read the same source.",
            ));
        }
        Ok(Endpoint {
            at,
            source: first.source.clone(),
            fields,
        })
    }

    // This check is deliberately syntactic. The normal binder and target
    // contract still have to resolve and validate every generated read.
    fn graph_field(&self, at: u32) -> BR<Field> {
        let error = || {
            self.graph_error(
                at,
                "Use a direct Int or Text column of a source and shape declared in this file.",
            )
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
        if fields.next().is_some() || self.r(field, RULE_fieldDeriveClause).is_some() {
            return Err(error());
        }
        let kind = match self.text(ty).as_str() {
            "Int" => Component::Int,
            "Text" => Component::Text,
            _ => return Err(error()),
        };
        Ok(Field {
            at,
            source,
            name,
            kind,
        })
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
        projection: Projection,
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
        let distinct = if matches!(projection, Projection::Distinct) {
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
                (
                    "group_by_clause",
                    match projection {
                        Projection::Group(keys) => obj(
                            "GroupByClause",
                            vec![("span", self.graph_span(at)), ("items", J::Arr(keys))],
                        ),
                        _ => J::Null,
                    },
                ),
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

    fn graph_join(&mut self, previous: &str, from: &Endpoint, first: bool) -> BR<J> {
        let width = from.fields.len();
        let at = from.at;
        let mut test = None;
        for (i, field) in from.fields.iter().enumerate() {
            let eq = obj(
                "ComparisonExpr",
                vec![
                    ("span", self.graph_span(field.at)),
                    (
                        "left",
                        self.graph_read(field.at, previous, &column("vertex", width, i)),
                    ),
                    ("operator", J::s("==")),
                    ("right", self.field_read(field, first)),
                ],
            );
            test = Some(match test {
                None => eq,
                Some(left) => obj(
                    "BinaryExpr",
                    vec![
                        ("span", self.graph_span(field.at)),
                        ("left", left),
                        ("operator", J::s("and")),
                        ("right", eq),
                    ],
                ),
            });
        }
        let test = test.ok_or_else(|| self.incomplete(at))?;
        let on = obj(
            "JoinOnClause",
            vec![("span", self.graph_span(at)), ("expression", test)],
        );
        Ok(obj(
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
        ))
    }

    fn edge_fields(&mut self, at: u32, source: &str, width: usize) -> Vec<J> {
        let mut items = Vec::new();
        for base in ["vertex", "edge_key"] {
            for i in 0..width {
                let label = column(base, width, i);
                let read = self.graph_read(at, source, &label);
                items.push(self.graph_item(at, &label, read));
            }
        }
        items
    }

    // Count the edges in the same snapshot that supplies their endpoints.
    // A constant key gives every row the same partition on every backend.
    fn edge_count(&mut self, at: u32, input: &str) -> J {
        let callee = obj(
            "NameExpr",
            vec![("span", self.graph_span(at)), ("name", J::s("count"))],
        );
        let call = obj(
            "CallExpr",
            vec![
                ("span", self.graph_span(at)),
                ("callee", callee),
                ("arguments", J::Arr(vec![])),
                ("aggregate_order_by", J::Arr(vec![])),
            ],
        );
        let spec = obj(
            "WindowSpec",
            vec![
                ("span", self.graph_span(at)),
                (
                    "partition_by",
                    J::Arr(vec![self.graph_read(at, input, "bucket")]),
                ),
                ("order_by", J::Arr(vec![])),
                ("frame", omitted_frame()),
            ],
        );
        let identity = obj(
            "WindowFunctionIdentity",
            vec![
                ("namespace", J::Arr(vec![])),
                ("name", J::s("count")),
                ("role", J::s("window_function")),
            ],
        );
        obj(
            "WindowExpr",
            vec![
                ("span", self.graph_span(at)),
                ("call", call),
                ("spec", spec),
                ("identity", identity),
                ("use_kind", J::s("inline")),
                ("base", J::Null),
                ("nth_direction", J::Null),
                ("null_treatment", J::Null),
            ],
        )
    }

    // A shortest walk never needs a repeated edge. For distances, cap
    // expansion at the number of edges and deduplicate (vertex, depth)
    // at each step. Incoming keys never participate in either fixed point.
    fn reachable(
        &mut self,
        body: u32,
        [anchor, from, to]: [Endpoint; 3],
        distances: bool,
        out: &mut Vec<J>,
    ) -> BR<J> {
        let mut operands = Vec::new();
        let width = anchor.fields.len();
        for (endpoint, edge) in [(&anchor, false), (&to, true)] {
            let at = endpoint.at;
            let mut items = Vec::new();
            for (i, field) in endpoint.fields.iter().enumerate() {
                let value = self.field_read(field, true);
                items.push(self.graph_item(field.at, &column("vertex", width, i), value));
            }
            for (i, field) in from.fields.iter().enumerate() {
                let (span, key) = if edge {
                    (field.at, self.field_read(field, true))
                } else {
                    (at, self.graph_literal(at, J::Null))
                };
                items.push(self.graph_item(span, &column("edge_key", width, i), key));
            }
            let mut source = endpoint.source.clone();
            if distances {
                let zero = self.graph_literal(at, J::int(0));
                let value = if edge {
                    // Parallel edges never shorten a walk. Deduplicate their
                    // endpoints before counting so they add no extra rounds.
                    // Keep DISTINCT over direct source fields alone.
                    let unique =
                        self.graph_select(at, &source, items, vec![], false, Projection::Distinct);
                    source = self.graph_layer(body, at, unique, out)?;
                    items = self.edge_fields(at, &source, width);
                    items.push(self.graph_item(at, "bucket", zero));
                    let raw =
                        self.graph_select(at, &source, items, vec![], false, Projection::Rows);
                    source = self.graph_layer(body, at, raw, out)?;
                    items = self.edge_fields(at, &source, width);
                    self.edge_count(at, &source)
                } else {
                    zero
                };
                items.push(self.graph_item(at, "distance", value));
            }
            let input = self.graph_select(at, &source, items, vec![], false, Projection::Rows);
            let name = self.graph_layer(body, at, input, out)?;
            operands.push(self.graph_operand(at, &name));
        }
        let union = self.graph_union(body, operands, "recursive_union", "distinct")?;
        let name = self.graph_layer(body, body, union, out)?;
        if distances {
            return Ok(self.minimum_distance(body, &name, width));
        }
        let mut items = Vec::new();
        for i in 0..width {
            let label = column("vertex", width, i);
            let read = self.graph_read(body, &name, &label);
            items.push(self.graph_item(body, &label, read));
        }
        Ok(self.graph_select(body, &name, items, vec![], false, Projection::Distinct))
    }

    fn graph_operand(&mut self, at: u32, name: &str) -> J {
        obj(
            "SetOperand",
            vec![("span", self.graph_span(at)), ("relation_name", J::s(name))],
        )
    }

    // Each layer reads its predecessor once. Paths have fixed typed
    // columns so neither NULL nor a delimiter in a text key is ambiguous.
    fn physical_walk(
        &mut self,
        body: u32,
        limit: usize,
        [anchor, from, to]: [Endpoint; 3],
        output: Output,
        out: &mut Vec<J>,
    ) -> BR<J> {
        let width = anchor.fields.len();
        let mut operands = Vec::new();
        let mut previous = anchor.source.clone();
        let depth_column = if output == Output::Distances {
            "distance"
        } else {
            "depth"
        };
        for depth in 0..=limit.max(1) {
            let endpoint = if depth == 0 { &anchor } else { &to };
            let at = endpoint.at;
            let mut items = Vec::new();
            for (i, field) in endpoint.fields.iter().enumerate() {
                let read = self.field_read(field, depth <= 1);
                items.push(self.graph_item(field.at, &column("vertex", width, i), read));
            }
            let number = self.graph_literal(at, J::int(depth));
            items.push(self.graph_item(at, depth_column, number));
            if output == Output::Paths {
                for step in 0..depth {
                    for i in 0..width {
                        let path = column(&format!("path_{step}"), width, i);
                        let label = if step + 1 == depth {
                            column("vertex", width, i)
                        } else {
                            path.clone()
                        };
                        let read = self.graph_read(at, &previous, &label);
                        items.push(self.graph_item(at, &path, read));
                    }
                }
            }
            let joins = if depth == 0 {
                vec![]
            } else {
                vec![self.graph_join(&previous, &from, depth == 1)?]
            };
            // Even a zero-step request must bind the declared edge source.
            let relation =
                self.graph_select(at, &previous, items, joins, depth > limit, Projection::Rows);
            previous = self.graph_layer(body, at, relation, out)?;
            // Only the final UNION can type a still-missing path segment.
            // No later join may consume such an untyped NULL.
            let operand = if output == Output::Paths {
                let mut items = Vec::new();
                for label in (0..width)
                    .map(|i| column("vertex", width, i))
                    .chain(["depth".to_owned()])
                {
                    let read = self.graph_read(at, &previous, &label);
                    items.push(self.graph_item(at, &label, read));
                }
                for step in 0..=limit {
                    for i in 0..width {
                        let label = column(&format!("path_{step}"), width, i);
                        let read = match step.cmp(&depth) {
                            std::cmp::Ordering::Less => self.graph_read(at, &previous, &label),
                            std::cmp::Ordering::Equal => {
                                self.graph_read(at, &previous, &column("vertex", width, i))
                            }
                            std::cmp::Ordering::Greater => self.graph_literal(at, J::Null),
                        };
                        items.push(self.graph_item(at, &label, read));
                    }
                }
                let row = self.graph_select(at, &previous, items, vec![], false, Projection::Rows);
                self.graph_layer(body, at, row, out)?
            } else {
                previous.clone()
            };
            operands.push(self.graph_operand(at, &operand));
        }
        let union = self.graph_union(body, operands, "union", "all")?;
        if output != Output::Distances {
            return Ok(union);
        }
        let name = self.graph_layer(body, body, union, out)?;
        Ok(self.minimum_distance(body, &name, width))
    }

    fn minimum_distance(&mut self, body: u32, name: &str, width: usize) -> J {
        let mut keys = Vec::new();
        let mut items = Vec::new();
        for i in 0..width {
            let label = column("vertex", width, i);
            let read = self.graph_read(body, name, &label);
            items.push(self.graph_item(body, &label, read));
            keys.push(obj(
                "GroupByItem",
                vec![
                    ("span", self.graph_span(body)),
                    ("key", self.graph_read(body, name, &label)),
                ],
            ));
        }
        let callee = obj(
            "NameExpr",
            vec![("span", self.graph_span(body)), ("name", J::s("min"))],
        );
        let min = obj(
            "CallExpr",
            vec![
                ("span", self.graph_span(body)),
                ("callee", callee),
                (
                    "arguments",
                    J::Arr(vec![self.graph_read(body, name, "distance")]),
                ),
                ("aggregate_order_by", J::Arr(vec![])),
            ],
        );
        items.push(self.graph_item(body, "distance", min));
        self.graph_select(body, name, items, vec![], false, Projection::Group(keys))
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
