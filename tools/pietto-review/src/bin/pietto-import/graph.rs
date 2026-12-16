//! Replay one typed recursive step over supplied rows, without running SQL.
use super::R;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Vertex = Option<i64>;
const MAX_INPUT_ROWS: usize = 4096;
const MAX_ROWS: usize = 8192;
const MAX_DERIVATIONS: usize = 32768;

#[derive(PartialEq)]
enum Mode {
    Distinct,
    DistinctDepth,
    All,
}

struct Row {
    vertex: Vertex,
    depth: usize,
    via: Vec<Value>,
}

struct Walk {
    mode: Mode,
    rows: Vec<Row>,
    seen: BTreeMap<(Vertex, usize), usize>,
    derivations: usize,
}

impl Walk {
    fn add(&mut self, vertex: Vertex, depth: usize, via: Value) -> R<()> {
        if self.derivations == MAX_DERIVATIONS {
            return Err("graph_budget");
        }
        self.derivations += 1;
        if self.mode != Mode::All {
            let key = (
                vertex,
                if self.mode == Mode::Distinct {
                    0
                } else {
                    depth
                },
            );
            // UNION suppresses duplicate expansion, but each input occurrence
            // is still a witness. A back edge can point to an earlier row.
            if let Some(&index) = self.seen.get(&key) {
                self.rows[index].via.push(via);
                return Ok(());
            }
            self.seen.insert(key, self.rows.len());
        }
        if self.rows.len() == MAX_ROWS {
            return Err("graph_budget");
        }
        self.rows.push(Row {
            vertex,
            depth,
            via: vec![via],
        });
        Ok(())
    }
}

fn list(value: &Value) -> R<&[Value]> {
    let rows = value.as_array().ok_or("graph_input")?;
    if rows.len() > MAX_INPUT_ROWS {
        return Err("graph_budget");
    }
    Ok(rows)
}

fn vertex(value: &Value) -> R<Vertex> {
    if value.is_null() {
        Ok(None)
    } else {
        value.as_i64().map(Some).ok_or("graph_vertex")
    }
}

pub(super) fn replay(input: &Value) -> R<Value> {
    let object = input.as_object().ok_or("graph_input")?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "mode" | "max_depth" | "anchors" | "edges"))
    {
        return Err("graph_input");
    }
    let mode = match input["mode"].as_str() {
        Some("distinct") => Mode::Distinct,
        Some("distinct_depth") => Mode::DistinctDepth,
        Some("all") => Mode::All,
        _ => return Err("graph_mode"),
    };
    let bound = match object.get("max_depth") {
        None if mode == Mode::Distinct => None,
        Some(n) => Some(n.as_u64().filter(|&v| v <= 256).ok_or("graph_depth")? as usize),
        _ => return Err("graph_depth"),
    };
    let mut walk = Walk {
        mode,
        rows: vec![],
        seen: BTreeMap::new(),
        derivations: 0,
    };
    for (index, anchor) in list(&input["anchors"])?.iter().enumerate() {
        walk.add(vertex(anchor)?, 0, json!({"anchor":index}))?;
    }
    let mut edges = BTreeMap::new();
    for (index, edge) in list(&input["edges"])?.iter().enumerate() {
        let [src, dst] = edge.as_array().ok_or("graph_edge")?.as_slice() else {
            return Err("graph_edge");
        };
        let dst = vertex(dst)?;
        // SQL equality never joins NULL, even to NULL.
        if let Some(src) = vertex(src)? {
            edges.entry(src).or_insert_with(Vec::new).push((index, dst));
        }
    }

    // Appending to the worklist preserves breadth-first discovery. Before
    // inspecting a boundary row, all rows through that depth are known.
    let mut cursor = 0;
    let mut truncated = false;
    while cursor < walk.rows.len() {
        let parent = cursor;
        cursor += 1;
        let Row { vertex, depth, .. } = walk.rows[parent];
        let Some(next) = vertex.and_then(|v| edges.get(&v)) else {
            continue;
        };
        if Some(depth) == bound {
            truncated = walk.mode != Mode::Distinct
                || next
                    .iter()
                    .any(|&(_, dst)| !walk.seen.contains_key(&(dst, 0)));
            if truncated {
                break;
            }
            continue;
        }
        for &(edge, dst) in next {
            walk.add(dst, depth + 1, json!({"parent":parent,"edge":edge}))?;
        }
    }
    let at_bound = walk.rows.last().is_some_and(|row| Some(row.depth) == bound);
    let rows = walk
        .rows
        .into_iter()
        .map(|r| {
            json!({
                "vertex":r.vertex, "depth":r.depth, "via":r.via
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "operation":"replay_graph","mode":input["mode"],"max_depth":bound,
        "at_bound":at_bound,"termination":if truncated { "depth_bound" } else { "fixed_point" },
        "derivations":walk.derivations,"rows":rows
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diamond_retains_both_witnesses_even_with_one_result() {
        let mut graph = json!({"mode":"distinct", "anchors":[1],
            "edges":[[1,2],[1,3],[2,4],[3,4],[4,1]]});
        let result = replay(&graph).unwrap();
        assert_eq!(result["termination"], "fixed_point");
        assert_eq!(result["at_bound"], false);
        assert_eq!(result["derivations"], 6);
        assert_eq!(
            result["rows"],
            json!([
                {"vertex":1, "depth":0, "via":[{"anchor":0},{"parent":3,"edge":4}]},
                {"vertex":2, "depth":1, "via":[{"parent":0,"edge":0}]},
                {"vertex":3, "depth":1, "via":[{"parent":0,"edge":1}]},
                {"vertex":4, "depth":2, "via":[{"parent":1,"edge":2},{"parent":2,"edge":3}]}
            ])
        );

        graph["max_depth"] = json!(3);
        graph["mode"] = json!("distinct_depth");
        let by_depth = replay(&graph).unwrap();
        assert_eq!(
            by_depth["rows"][4],
            json!({"vertex":1,"depth":3,"via":[{"parent":3,"edge":4}]})
        );
        assert_eq!(by_depth["termination"], "depth_bound");
        graph["mode"] = json!("all");
        let all = replay(&graph).unwrap();
        assert_eq!(all["derivations"], 7);
        assert_eq!(all["rows"][5]["via"], json!([{"parent":3,"edge":4}]));
        assert_eq!(all["rows"][6]["via"], json!([{"parent":4,"edge":4}]));
    }

    #[test]
    fn boundary_looks_one_step_ahead_under_the_selected_equality() {
        let mut graph = json!({"mode":"distinct", "anchors":[1], "max_depth":1,
            "edges":[[1,2],[1,3],[2,3],[3,1]]});
        let done = replay(&graph).unwrap();
        assert_eq!(done["at_bound"], true);
        assert_eq!(done["termination"], "fixed_point");
        assert_eq!(done["derivations"], 3);
        graph["edges"][3] = json!([3, 4]);
        assert_eq!(replay(&graph).unwrap()["termination"], "depth_bound");
        graph["max_depth"] = json!(0);
        assert_eq!(replay(&graph).unwrap()["termination"], "depth_bound");
        graph["edges"] = json!([[1, 1]]);
        assert_eq!(replay(&graph).unwrap()["termination"], "fixed_point");
        graph["mode"] = json!("all");
        assert_eq!(replay(&graph).unwrap()["termination"], "depth_bound");
        graph["edges"] = json!([]);
        let leaf = replay(&graph).unwrap();
        assert_eq!(leaf["termination"], "fixed_point");
        assert_eq!(leaf["at_bound"], true);
    }

    #[test]
    fn nulls_collapse_for_union_and_never_join() {
        let mut graph = json!({"mode":"distinct", "anchors":[], "max_depth":2,
            "edges":[[null,5],[1,null],[1,null]]});
        let empty = replay(&graph).unwrap();
        assert_eq!(empty["rows"], json!([]));
        assert_eq!(empty["at_bound"], false);
        graph["anchors"] = json!([null, null, 1, 1]);
        let distinct = replay(&graph).unwrap();
        assert_eq!(
            distinct["rows"][0]["via"],
            json!([
                {"anchor":0},{"anchor":1},{"parent":1,"edge":1},{"parent":1,"edge":2}
            ])
        );
        assert_eq!(distinct["rows"].as_array().unwrap().len(), 2);
        graph["mode"] = json!("all");
        let result = replay(&graph).unwrap();
        assert_eq!(result["derivations"], 8);
        assert_eq!(
            result["rows"][7],
            json!({"vertex":null,"depth":1,"via":[{"parent":3,"edge":2}]})
        );
        assert_eq!(result["termination"], "fixed_point");
        assert_eq!(result["at_bound"], false);
    }

    #[test]
    fn schema_and_types_are_explicit_even_for_disconnected_edges() {
        let mut graph =
            json!({"mode":"distinct", "anchors":[i64::MIN], "edges":[[i64::MIN,i64::MAX]]});
        assert_eq!(replay(&graph).unwrap()["rows"][1]["vertex"], i64::MAX);
        for (key, invalid, error) in [
            ("extra", json!(null), "graph_input"),
            ("mode", json!("union"), "graph_mode"),
            ("anchors", json!(null), "graph_input"),
            ("anchors", json!([u64::MAX]), "graph_vertex"),
            ("anchors", json!([1.0]), "graph_vertex"),
            ("edges", json!([[null, "1"]]), "graph_vertex"),
            ("edges", json!([[1, 2, 3]]), "graph_edge"),
            ("max_depth", json!(null), "graph_depth"),
            ("max_depth", json!(257), "graph_depth"),
            ("max_depth", json!(-1), "graph_depth"),
        ] {
            let mut bad = graph.clone();
            bad[key] = invalid;
            assert_eq!(replay(&bad), Err(error), "{bad}");
        }
        for mode in ["all", "distinct_depth"] {
            graph["mode"] = json!(mode);
            assert_eq!(replay(&graph), Err("graph_depth"));
        }
    }

    #[test]
    fn exhaustion_refuses_the_whole_result_including_duplicate_work() {
        let mut graph = json!({"mode":"all","anchors":[1],"edges":[[1,1],[1,1]],"max_depth":13});
        assert_eq!(replay(&graph), Err("graph_budget"));
        graph["mode"] = json!("distinct_depth");
        graph["edges"] = json!(vec![[1, 1]; MAX_INPUT_ROWS]);
        assert_eq!(replay(&graph), Err("graph_budget"));
        graph["edges"] = json!([]);
        graph["anchors"] = json!(vec![1; MAX_INPUT_ROWS + 1]);
        assert_eq!(replay(&graph), Err("graph_budget"));
    }
}
