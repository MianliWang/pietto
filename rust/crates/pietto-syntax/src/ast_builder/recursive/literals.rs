//! Breadth-first expansion over typed literal keys. A path shares its
//! prefix with its parent and materializes cells only at the VALUES boundary.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Scalar {
    Int(i64),
    Text(Rc<str>),
}

type Vertex = Vec<Option<Scalar>>;

#[derive(Clone)]
struct Point {
    at: u32,
    key: Vertex,
    locations: Vec<u32>,
}

struct Row {
    point: Point,
    depth: usize,
    parent: Option<usize>,
}

impl B<'_, '_> {
    fn component(&self, at: u32) -> BR<Option<Scalar>> {
        if self.t(at, NONE).is_some() {
            return Ok(None);
        }
        if let Some(k) = self.t(at, STRING) {
            return Ok(Some(Scalar::Text(self.decode_string(k)?.into())));
        }
        let err = || self.graph_error(at, "Use a signed 64-bit integer, a string or None.");
        let k = self.t(at, NUMBER).ok_or_else(err)?;
        let J::Int(number) = self.decode_number(k)? else {
            return Err(err());
        };
        let mut digits = number.decimal_unlimited();
        if self.t(at, MINUS).is_some() {
            digits.insert(0, '-');
        }
        digits
            .parse()
            .map(|n| Some(Scalar::Int(n)))
            .map_err(|_| err())
    }

    fn point(&self, at: u32, kinds: &mut [Option<Component>]) -> BR<Point> {
        let locations = self.rs(at, RULE_recursiveValue);
        let mut key = Vec::new();
        for (&n, expected) in locations.iter().zip(kinds) {
            let cell = self.component(n)?;
            if let Some(value) = &cell {
                let kind = match value {
                    Scalar::Int(_) => Component::Int,
                    Scalar::Text(_) => Component::Text,
                };
                if expected.is_some_and(|known| known != kind) {
                    return Err(self.graph_error(
                        n,
                        "Use matching Int or Text types in each vertex position.",
                    ));
                }
                *expected = Some(kind);
            }
            key.push(cell);
        }
        Ok(Point { at, locations, key })
    }

    fn walk(
        &mut self,
        anchors: &[u32],
        steps: &[u32],
        kinds: &mut [Option<Component>],
        limit: Option<usize>,
        distinct: bool,
    ) -> BR<Vec<Row>> {
        let roots = anchors
            .iter()
            .map(|&n| self.point(n, kinds))
            .collect::<BR<Vec<_>>>()?;
        let mut edges: BTreeMap<Vertex, Vec<Point>> = BTreeMap::new();
        let (pairs, tail) = steps.as_chunks::<2>();
        if let Some(&at) = tail.first() {
            return Err(self.graph_error(at, "A step must supply both endpoints."));
        }
        for &[start, end] in pairs {
            // Validate both ends even for unreachable steps. A NULL component
            // prevents a true equality, but still participates in set identity.
            let src = self.point(start, kinds)?;
            let dst = self.point(end, kinds)?;
            if src.key.iter().all(Option::is_some) {
                edges.entry(src.key).or_default().push(dst);
            }
        }
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        let mut add = |b: &mut Self, rows: &mut Vec<Row>, row: Row| -> BR<()> {
            if distinct && !seen.insert(row.point.key.clone()) {
                return Ok(());
            }
            if rows.len() >= 1000 || b.recursive_budget.rows >= 4096 {
                return Err(b.graph_error(
                    row.point.at,
                    "Recursive expansion exceeds 1000 rows per graph or 4096 rows per file.",
                ));
            }
            b.recursive_budget.rows += 1;
            rows.push(row);
            Ok(())
        };
        for point in roots {
            add(
                self,
                &mut rows,
                Row {
                    point,
                    depth: 0,
                    parent: None,
                },
            )?;
        }
        // First visits are shortest even with cycles and parallel edges.
        let mut cursor = 0;
        while let Some(row) = rows.get(cursor) {
            let depth = row.depth;
            if Some(depth) == limit {
                break;
            }
            if let Some(next) = edges.get(&row.point.key) {
                for point in next {
                    add(
                        self,
                        &mut rows,
                        Row {
                            point: point.clone(),
                            depth: depth + 1,
                            parent: Some(cursor),
                        },
                    )?;
                }
            }
            cursor += 1;
        }
        Ok(rows)
    }

    fn vertex_cells(
        &mut self,
        at: u32,
        point: Option<&Point>,
        width: usize,
        cells: &mut Vec<J>,
    ) -> BR<()> {
        for i in 0..width {
            let pos = point
                .and_then(|p| p.locations.get(i))
                .copied()
                .unwrap_or(at);
            let value = match point.and_then(|p| p.key.get(i)).and_then(Option::as_ref) {
                None => J::Null,
                Some(Scalar::Int(n)) => J::int(*n),
                Some(Scalar::Text(s)) => {
                    self.recursive_budget.text_bytes =
                        self.recursive_budget.text_bytes.saturating_add(s.len());
                    if self.recursive_budget.text_bytes > 4 * 1024 * 1024 {
                        return Err(self.graph_error(
                            pos,
                            "Recursive expansion exceeds 4 MiB of UTF-8 text per file.",
                        ));
                    }
                    J::s(s.as_ref())
                }
            };
            cells.push(self.graph_literal(pos, value));
        }
        Ok(())
    }

    pub(super) fn literal_graph(
        &mut self,
        body: u32,
        inputs: (&[u32], &[u32]),
        width: usize,
        limit: Option<usize>,
        output: Output,
        out: &mut Vec<J>,
    ) -> BR<J> {
        let mut kinds = vec![None; width];
        let distances = output == Output::Distances;
        let rows = self.walk(
            inputs.0,
            inputs.1,
            &mut kinds,
            limit,
            limit.is_none() || distances,
        )?;
        let keys = |base: &str| {
            kinds
                .iter()
                .enumerate()
                .map(|(i, ty)| (column(base, width, i), ty.unwrap_or(Component::Int), true))
                .collect::<Vec<_>>()
        };
        let mut fields = keys("vertex");
        if distances || limit.is_some() {
            fields.push((
                if distances { "distance" } else { "depth" }.to_owned(),
                Component::Int,
                false,
            ));
        }
        let path_len = if output == Output::Paths {
            limit.map_or(0, |n| n + 1)
        } else {
            0
        };
        for step in 0..path_len {
            fields.extend(keys(&format!("path_{step}")));
        }
        let columns = fields
            .iter()
            .map(|(name, kind, nullable)| {
                let nullability = if *nullable {
                    J::s("nullable")
                } else {
                    self.nullability(None)
                };
                let ty = obj(
                    "TypeExpr",
                    vec![
                        ("span", self.graph_span(body)),
                        ("name", J::s(kind.name())),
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

        // A filtered placeholder keeps the empty graph typed even on engines
        // that need a nonempty VALUES relation.
        let mut values = Vec::new();
        for n in 0..rows.len().max(1) {
            let row = rows.get(n);
            let at = row.map_or(body, |r| r.point.at);
            let mut cells = Vec::new();
            self.vertex_cells(at, row.map(|r| &r.point), width, &mut cells)?;
            if distances || limit.is_some() {
                cells.push(self.graph_literal(at, J::int(row.map_or(0, |r| r.depth))));
            }
            if path_len > 0 {
                let mut path = vec![None; path_len];
                let mut prev = row;
                while let Some(r) = prev {
                    let p = path.get_mut(r.depth).ok_or_else(|| self.incomplete(at))?;
                    *p = Some(&r.point);
                    prev = r.parent.and_then(|i| rows.get(i));
                }
                for point in path {
                    self.vertex_cells(at, point, width, &mut cells)?;
                }
            }
            values.push(obj(
                "ValuesRow",
                vec![("span", self.graph_span(at)), ("values", J::Arr(cells))],
            ));
        }

        let values = obj(
            "ValuesBody",
            vec![
                ("span", self.graph_span(body)),
                ("columns", J::Arr(columns)),
                ("rows", J::Arr(values)),
            ],
        );
        if !rows.is_empty() {
            return Ok(values);
        }
        let name = self.graph_layer(body, body, values, out)?;
        let items = fields
            .iter()
            .map(|(column, _, _)| {
                let read = self.graph_read(body, &name, column);
                self.graph_item(body, column, read)
            })
            .collect();
        Ok(self.graph_select(body, &name, items, vec![], true, Projection::Rows))
    }
}
