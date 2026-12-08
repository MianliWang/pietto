//! The project semantic passes' frame model (`_project::semantic_frames`) against 0.2.3's
//! frames, measured per site and node kind on CPython 3.13.13 (`tools/capbound3/frames.py`;
//! vectors `fixtures/semantic_frames.txt` from `tools/capbound3/fixture.py`, 40 and 60 terms).
//! A path refuses when its deepest frame, the pass's own depth plus the pass's deepest frame
//! below it, passes 1000; the model must reach every measured frame (no under-refusal) and
//! pass it only on the shapes listed in `OVER` (R-CPY).

use pietto_project_core::_project::semantic_frames::{Pass, deepest_frame};

/// Python's frame depth at (the semantic pass, the completion) per path. A LEGACY_FLAT project
/// has no completion; its check's walks (the second column of a `v1` vector) never raise.
const V2: [(&str, i64, i64); 5] = [
    ("check", 8, 9),
    ("explain", 8, 8),
    ("emit", 11, 11),
    ("emit.all", 8, 8),
    ("lsp", 11, 12),
];
const V1: [(&str, i64, i64); 2] = [("check", 8, -1000), ("lsp", 11, -1000)];

/// (mode, shape, frames the model adds on every path): over-refusals kept (R-CPY). A non-number
/// call (`coalesce`) peaks a frame lower than `abs` (the parser refuses either nested past 90);
/// a joined HAVING's `not` and `is None`, which only `__hash__` walks (1 frame per level: a bound
/// near 980 levels); `flag` conjuncts of an `on` (the joined walks stop at its comparisons).
const OVER: &[(&str, &str, i64)] = &[
    ("v1", "agg.coalesce", 1),
    ("v1", "group.coalesce", 1),
    ("v1", "letv.coalesce", 2),
    ("v1", "sel.coalesce", 1),
    ("v1", "selq.coalesce", 1),
    ("v2", "agg.coalesce", 1),
    ("v2", "group.coalesce", 1),
    ("v2", "letv.coalesce", 1),
    ("v2", "order.coalesce", 1),
    ("v2", "sel.coalesce", 1),
    ("v2", "selq.coalesce", 1),
    ("v2", "jhaving.isnull", 2),
    ("v2", "jhaving.not", 2),
    ("v2", "on.band", 2),
    ("v2", "on.bor", 2),
];

/// Whole sites over by the same frames on every kind (as `OVER`): a LEGACY_FLAT `let` value
/// read as a group key costs a frame more than one that is not, and the model counts it; a
/// LEGACY_FLAT window partition, which only `__hash__` walks, a frame less than its order.
const OVER_SITES: &[(&str, &str, i64)] = &[("v1", "letv", 1), ("v1", "part", 1)];

#[test]
fn the_frame_model_reaches_the_oracles_frames() {
    let text = include_str!("fixtures/semantic_frames.txt");
    let mut wrong = Vec::new();
    let mut vectors = 0;
    for record in text.split("@ ").skip(1) {
        let (head, source) = record.split_once('\n').expect("a record head");
        let fields: Vec<&str> = head.split(' ').collect();
        let [mode, shape, n, semantic, second] = fields[..] else {
            panic!("record head {head}");
        };
        let (semantic, second): (i64, i64) = (semantic.parse().unwrap(), second.parse().unwrap());
        let parsed = pietto_syntax::parser_api::parse_source(source, None);
        let script = parsed.ast.expect("the shape parses");
        let legacy = mode == "v1";
        let model = |pass| deepest_frame(&parsed.nodes, &[script], legacy, pass);
        let (semantic_model, second_model) = (model(Pass::Semantic), model(Pass::Completion));
        let over = OVER
            .iter()
            .find(|(m, s, _)| *m == mode && *s == shape)
            .or_else(|| {
                OVER_SITES
                    .iter()
                    .find(|(m, site, _)| *m == mode && shape.split('.').next() == Some(*site))
            })
            .map_or(0, |(_, _, frames)| *frames);
        for (path, first_depth, second_depth) in if legacy { &V1[..] } else { &V2[..] } {
            let oracle = (first_depth + semantic).max(second_depth + second);
            let rust = (first_depth + semantic_model).max(second_depth + second_model);
            if rust - oracle != over {
                wrong.push(format!(
                    "{mode} {shape} n={n} {path}: oracle {oracle} ({semantic}, {second}), \
                     model {rust} ({semantic_model}, {second_model})"
                ));
            }
        }
        vectors += 1;
    }
    assert_eq!(vectors, 596);
    assert!(
        wrong.is_empty(),
        "{} paths differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
