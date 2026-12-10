//! `semantic.window_semantics` against the oracle over the corpus windows:
//!
//! ```text
//! PIETTO_WINDOW_DUMP=<tools/oracle-dumps/dump_windows.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test integration window_semantics:: -- --ignored --nocapture
//! ```
//!
//! The dump tool drives the oracle's module through every entry point for
//! each window-bearing relation and writes one line per step; this runs the
//! same driver on the decoded document and compares the lines.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Expr, FieldValue, Id, NodeId, NodeKind, Span, WindowFrameBound, WindowFrameUnit,
    WindowUseKind,
};
use pietto_ast::codec::decode_document;
use pietto_semantic::py::{
    ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as Composed,
    ExcludedFrameMembershipViewOrPeerGroupConstructionFailure as Excluded,
    NamedWindowOccurrenceOrWindowUseOccurrence as Owner,
    PeerGroupPartitionOrPeerGroupConstructionFailure as Peers,
    RangeFrameLogicalViewOrRangeOffsetOrderingFailure as RangeView,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as Namespace, TableDefOrQueryDef,
    ValidatedFrameOrValidatedFrameNotApplicable as Frame,
    ValidatedWindowSpecificationOrWindowSpecificationValidationFailureEtcc2b734 as Validation,
};
use pietto_semantic::semantic::window_semantics as w;
use pyvalue::PyError;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

const SIZE: i64 = 3;
const OUTCOMES: [&str; 5] = ["EQ", "NE", "SPLIT", "UN", "MIX"];

struct Out {
    ast: Ast,
    index: HashMap<NodeId, usize>,
    lines: Vec<String>,
}

impl Out {
    fn n(&self, raw: Option<NodeId>) -> String {
        raw.map_or_else(|| "-".to_owned(), |raw| self.index[&raw].to_string())
    }
    fn ids(&self, raws: impl IntoIterator<Item = NodeId>) -> String {
        let items: Vec<String> = raws.into_iter().map(|raw| self.n(Some(raw))).collect();
        format!("[{}]", items.join(","))
    }
    fn step<T>(&mut self, label: &str, result: Result<T, PyError>) -> Option<T> {
        result
            .map_err(|error| {
                self.lines
                    .push(format!("{label} !{}: {}", error.kind.name(), error.message))
            })
            .ok()
    }
}

fn py_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

fn py_opt(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |v| v.to_string())
}

fn py_list(values: impl IntoIterator<Item = i64>) -> String {
    let items: Vec<String> = values.into_iter().map(|v| v.to_string()).collect();
    format!("[{}]", items.join(", "))
}

fn span(s: &Span) -> String {
    format!(
        "{}:{}:{}-{}:{}",
        s.path.as_deref().map_or("None", |p| p.as_str().unwrap()),
        s.line,
        s.column,
        s.end_line,
        s.end_column
    )
}

fn occ(o: &Owner) -> String {
    match o {
        Owner::NamedWindowOccurrence(o) => format!("D{}", o.declaration_position),
        Owner::WindowUseOccurrence(o) => {
            format!("U{}:{}", o.selected_output_ordinal, o.kind.value())
        }
    }
}

fn named(o: &Arc<w::NamedWindowOccurrence>) -> String {
    occ(&Owner::NamedWindowOccurrence(o.clone()))
}

fn prov(p: Option<&Arc<w::NamedWindowComponentProvenance>>) -> String {
    p.map_or_else(
        || "-".to_owned(),
        |p| {
            format!(
                "{}/{}/{}",
                p.component.value(),
                p.origin.value(),
                p.source.as_ref().map_or_else(|| "-".to_owned(), occ)
            )
        },
    )
}

fn bound(o: &Out, b: Option<Id<WindowFrameBound>>) -> String {
    b.map_or_else(
        || "-".to_owned(),
        |b| {
            let b = o.ast.get(b);
            format!("{}@{}", b.kind.value(), o.n(b.offset.map(Expr::raw)))
        },
    )
}

fn frame(o: &Out, f: &w::ResolvedWindowFrame) -> String {
    format!(
        "{}/{}/{}/{}/{}/{}/{}",
        f.applicability.value(),
        f.origin.value(),
        o.n(Some(f.authored.raw())),
        f.unit.map_or("-", WindowFrameUnit::value),
        bound(o, f.start),
        bound(o, f.end),
        f.exclusion.map_or("-", w::WindowFrameExclusion::value)
    )
}

fn issues(o: &Out, items: &[Arc<w::NamedWindowResolutionIssue>]) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|i| {
            format!(
                "{} {} {} {} [{}] [{}] {}",
                i.kind.value(),
                i.name,
                i.owner.as_ref().map_or_else(|| "-".to_owned(), occ),
                o.n(i.reference.map(Id::raw)),
                i.occurrences
                    .iter()
                    .map(named)
                    .collect::<Vec<_>>()
                    .join(","),
                i.cycle.iter().map(named).collect::<Vec<_>>().join(","),
                i.component.map_or("-", w::NamedWindowComponentKind::value)
            )
        })
        .collect();
    parts.join(";")
}

fn spec(o: &Out, r: &w::ResolvedWindowSpecification) -> String {
    format!(
        "auth={} P={} O={} po={} oo={} F={}",
        span(&r.authored.span),
        o.ids(r.partition_by.iter().map(|e| e.raw())),
        o.ids(r.order_by.iter().map(|e| e.raw())),
        r.partition_origin.value(),
        r.ordering_origin.value(),
        frame(o, &r.frame)
    )
}

fn validation(o: &Out, v: &Validation) -> String {
    match v {
        Validation::WindowSpecificationValidationFailure(v) => {
            let parts: Vec<String> = v
                .issues
                .iter()
                .map(|i| {
                    let mut extra = String::new();
                    if let Some(failure) = &i.structural_failure {
                        let kinds: Vec<&str> = failure.failures.iter().map(|f| f.value()).collect();
                        extra = format!("({})", kinds.join(","));
                    }
                    if !i.nested_expressions.is_empty() {
                        extra = o.ids(i.nested_expressions.iter().map(|e| e.raw()));
                    }
                    format!("{}{extra}", i.kind.value())
                })
                .collect();
            format!("VF {}", parts.join(";"))
        }
        Validation::ValidatedWindowSpecification(v) => match &v.frame {
            Frame::ValidatedFrameNotApplicable(_) => "V na".to_owned(),
            Frame::ValidatedFrame(f) => format!("V {}", f.classification.value()),
        },
    }
}

fn views(o: &mut Out, v: &Arc<w::ValidatedWindowSpecification>) {
    let Frame::ValidatedFrame(validated_frame) = &v.frame else {
        return;
    };
    let resolved = validated_frame.resolved.clone();
    if resolved.unit == Some(WindowFrameUnit::Rows) {
        for size in 1..=3 {
            for position in 0..size {
                let label = format!("RI {size} {position}");
                let result =
                    w::rows_frame_position_interval(&o.ast, validated_frame, size, position);
                if let Some(r) = o.step(&label, result) {
                    o.lines.push(format!(
                        "{label} {} {} {}",
                        r.start,
                        r.stop,
                        py_bool(r.empty())
                    ));
                }
            }
        }
    }
    let mut range_view = None;
    if resolved.unit == Some(WindowFrameUnit::Range) {
        let result = w::range_frame_logical_view(&o.ast, v);
        match o.step("RV", result) {
            Some(RangeView::RangeOffsetOrderingFailure(failure)) => {
                o.lines.push(format!("RF {}", failure.order_key_count));
            }
            Some(RangeView::RangeFrameLogicalView(rv)) => {
                let reqs: Vec<String> = rv
                    .offset_requirements
                    .iter()
                    .map(|q| {
                        format!(
                            "{}/{}/{}/{}/{}",
                            q.role.value(),
                            q.direction.value(),
                            q.orientation.value(),
                            o.n(Some(q.offset_expression(&o.ast).raw())),
                            o.n(Some(q.ordering_expression(&o.ast).raw()))
                        )
                    })
                    .collect();
                o.lines.push(format!(
                    "RV [{}] {} {} {} {} {}",
                    reqs.join(","),
                    rv.start_peer_boundary(&o.ast)
                        .map_or("-", w::RangePeerBoundaryKind::value),
                    rv.end_peer_boundary(&o.ast)
                        .map_or("-", w::RangePeerBoundaryKind::value),
                    py_bool(rv.requires_phase64_arithmetic()),
                    py_bool(rv.requires_whole_partition_peer_evidence()),
                    o.ids(rv.order_by().iter().map(|e| e.raw()))
                ));
                range_view = Some(rv);
            }
            None => {}
        }
    }
    let order_by = v.resolved.order_by.clone();
    for name in OUTCOMES {
        let outcome = |row: i64, key: usize| match name {
            "EQ" => w::PeerComparisonOutcome::Equal,
            "NE" => w::PeerComparisonOutcome::NotEqual,
            "SPLIT" if row == 0 => w::PeerComparisonOutcome::NotEqual,
            "SPLIT" => w::PeerComparisonOutcome::Equal,
            // the first key decides, so the unresolved later keys never matter
            "MIX" if key == 0 => w::PeerComparisonOutcome::NotEqual,
            _ => w::PeerComparisonOutcome::Unresolved,
        };
        let comparisons: Vec<Arc<w::PeerComparisonEvidence>> = (0..SIZE - 1)
            .flat_map(|row| {
                order_by.iter().enumerate().map(move |(key, ordering)| {
                    Arc::new(w::PeerComparisonEvidence {
                        left_row_position: row,
                        right_row_position: row + 1,
                        order_key_position: i64::try_from(key).unwrap(),
                        ordering: *ordering,
                        outcome: outcome(row, key),
                    })
                })
            })
            .collect();
        if name == "EQ" && !comparisons.is_empty() {
            // incomplete and reordered evidence are refused
            let missing = &comparisons[..comparisons.len() - 1];
            let result = w::build_peer_group_partition(SIZE, &order_by, missing);
            o.step("PM", result);
            let reversed: Vec<_> = comparisons.iter().rev().cloned().collect();
            let result = w::build_peer_group_partition(SIZE, &order_by, &reversed);
            o.step("PR", result);
        }
        let result = w::build_peer_group_partition(SIZE, &order_by, &comparisons);
        let Some(peers) = o.step(&format!("PG {name}"), result) else {
            continue;
        };
        match &peers {
            Peers::PeerGroupConstructionFailure(failure) => {
                o.lines
                    .push(format!("PF {name} {}", failure.unresolved.len()));
            }
            Peers::PeerGroupPartition(partition) => {
                let groups: Vec<String> = partition
                    .groups
                    .iter()
                    .map(|g| format!("{}:{}:{}", g.group_index, g.start, g.stop))
                    .collect();
                o.lines.push(format!("PG {name} {}", groups.join(",")));
                if resolved.unit == Some(WindowFrameUnit::Groups) {
                    let view = w::GroupsFrameLogicalView {
                        specification: v.clone(),
                        peers: partition.clone(),
                    };
                    let checked = view.__post_init__().map(|()| Arc::new(view));
                    if let Some(gv) = o.step(&format!("GV {name}"), checked) {
                        for position in 0..SIZE {
                            let label = format!("GI {name} {position}");
                            let result = w::groups_frame_interval(&o.ast, &gv, position);
                            if let Some(gi) = o.step(&label, result) {
                                o.lines.push(format!(
                                    "{label} {} {} {} {} {}",
                                    gi.start_group,
                                    gi.stop_group,
                                    gi.row_start(),
                                    gi.row_stop(),
                                    py_bool(gi.empty())
                                ));
                            }
                        }
                    }
                }
                if let Some(rv) = &range_view {
                    for role in w::RangeFrameBoundRole::ALL {
                        for position in 0..SIZE {
                            let label = format!("RB {name} {} {position}", role.value());
                            let result = w::resolve_range_current_row_boundary(
                                &o.ast, rv, *role, partition, position,
                            );
                            if let Some(rb) = o.step(&label, result) {
                                o.lines.push(format!("{label} {rb}"));
                            }
                        }
                    }
                }
            }
        }
        if name == "EQ" {
            // GROUP and TIES need the peer authority, and it must cover the partition
            for (label, size, authority) in [("XN", SIZE, None), ("XS", SIZE + 1, Some(&peers))] {
                let result = w::exclude_frame_membership(v, size, &(0..size), 0, authority);
                if let Some(Excluded::ExcludedFrameMembershipView(x)) = o.step(label, result) {
                    o.lines.push(format!("{label} {}", py_list(x.positions())));
                }
            }
        }
        if name == "SPLIT" && resolved.unit == Some(WindowFrameUnit::Rows) {
            // the clipped ROWS frame is the base, so the current row may lie outside it
            for position in 0..SIZE {
                let label = format!("XR {position}");
                let result =
                    w::rows_frame_position_interval(&o.ast, validated_frame, SIZE, position);
                let Some(r) = o.step(&label, result) else {
                    continue;
                };
                let result = w::exclude_frame_membership(
                    v,
                    SIZE,
                    &(r.start..r.stop),
                    position,
                    Some(&peers),
                );
                if let Some(Excluded::ExcludedFrameMembershipView(x)) = o.step(&label, result) {
                    o.lines.push(format!(
                        "{label} {} {}",
                        py_list(x.positions()),
                        py_bool(x.empty())
                    ));
                }
            }
        }
        for position in 0..SIZE {
            let label = format!("X {name} {position}");
            let result = w::exclude_frame_membership(v, SIZE, &(0..SIZE), position, Some(&peers));
            let Some(x) = o.step(&label, result) else {
                continue;
            };
            let x = match x {
                Excluded::PeerGroupConstructionFailure(_) => {
                    o.lines.push(format!("{label} failure"));
                    continue;
                }
                Excluded::ExcludedFrameMembershipView(x) => x,
            };
            let group = x.current_peer_group().expect("a canonical group");
            o.lines.push(format!(
                "{label} {} {} {}",
                py_list(x.positions()),
                py_bool(x.empty()),
                group.map_or_else(|| "-".to_owned(), |g| g.group_index.to_string())
            ));
            let values = [None, Some(pietto_semantic::py::Object), None];
            for treatment in w::WindowNullTreatment::ALL {
                let cv = w::frame_value_candidate_view(&x, &values, *treatment)
                    .expect("a candidate view");
                let pick = |function, nth, direction| {
                    py_opt(
                        w::select_frame_value_candidate(&cv, function, nth, direction)
                            .expect("a pick"),
                    )
                };
                let mut picks = vec![
                    pick(w::FrameValueFunctionKind::FirstValue, None, None),
                    pick(w::FrameValueFunctionKind::LastValue, None, None),
                ];
                for nth in 1..=3 {
                    for direction in w::WindowNthDirection::ALL {
                        picks.push(pick(
                            w::FrameValueFunctionKind::NthValue,
                            Some(nth),
                            Some(*direction),
                        ));
                    }
                }
                o.lines.push(format!(
                    "FV {name} {position} {} {} {}",
                    treatment.value(),
                    py_list(cv.positions.iter().copied()),
                    picks.join(" ")
                ));
            }
        }
    }
}

fn drive(o: &mut Out, definition: &TableDefOrQueryDef, raw: NodeId) {
    let result = w::resolve_named_window_namespace(&o.ast, definition);
    let namespace = match o.step("NS", result) {
        Some(Namespace::NamedWindowResolutionFailure(failure)) => {
            o.lines.push(format!("NF {}", issues(o, &failure.issues)));
            None
        }
        Some(Namespace::ResolvedNamedWindowNamespace(ns)) => {
            let templates: Vec<String> = ns
                .templates
                .iter()
                .map(|t| {
                    format!(
                        "T{}:{}:{}:{}:{}:{}:{}:{}",
                        o.n(Some(t.declaration.raw())),
                        o.n(t.base_template.as_ref().map(|b| b.declaration.raw())),
                        o.ids(t.partition_by.iter().map(|e| e.raw())),
                        o.ids(t.order_by.iter().map(|e| e.raw())),
                        o.n(t.frame.map(Id::raw)),
                        prov(t.partition_provenance.as_ref()),
                        prov(t.ordering_provenance.as_ref()),
                        prov(t.frame_provenance.as_ref())
                    )
                })
                .collect();
            let order: Vec<String> = ns.resolution_order.iter().map(named).collect();
            let line = format!(
                "NS {} {} R[{}]",
                o.n(Some(raw)),
                templates.join(" "),
                order.join(",")
            );
            o.lines.push(line);
            Some(ns)
        }
        None => None,
    };
    let select_items = match definition {
        TableDefOrQueryDef::TableDef(id) => o.ast.get(*id).select_items.clone(),
        TableDefOrQueryDef::QueryDef(id) => o.ast.get(*id).select_items.clone(),
    };
    for (ordinal, item) in select_items.iter().enumerate() {
        let Expr::WindowExpr(expression) = o.ast.get(*item).expression else {
            continue;
        };
        let window = o.ast.get(expression).clone();
        let identity = Arc::new(window.identity.clone());
        let args = o.ast.get(window.call).arguments.clone();
        for kind in w::WindowFunctionFramePolicyKind::ALL {
            let policy = Arc::new(w::WindowFunctionFramePolicy {
                identity: identity.clone(),
                kind: *kind,
            });
            let label = format!("{ordinal} {}", kind.value());
            let resolved = if window.use_kind == WindowUseKind::Inline {
                let authored = w::authored_window_specification_from_ast(&o.ast, window.spec);
                let result = w::resolve_authored_window_specification(
                    &mut o.ast,
                    &authored,
                    policy.required_frame_applicability(),
                );
                let Some(resolved) = o.step(&format!("AR {label}"), result) else {
                    continue;
                };
                o.lines.push(format!("AR {label} {}", spec(o, &resolved)));
                resolved
            } else {
                let Some(ns) = &namespace else {
                    continue;
                };
                let ordinal = i64::try_from(ordinal).unwrap();
                let result = w::compose_named_window_use(&o.ast, ns, expression, ordinal);
                let composed = match o.step(&format!("C {label}"), result) {
                    None => continue,
                    Some(Composed::NamedWindowUseResolutionFailure(failure)) => {
                        o.lines
                            .push(format!("CF {label} {}", issues(o, &failure.issues)));
                        continue;
                    }
                    Some(Composed::ComposedNamedWindowUse(composed)) => composed,
                };
                o.lines.push(format!(
                    "C {label} {} {} {} {} {} {} {}",
                    o.ids(composed.partition_by.iter().map(|e| e.raw())),
                    o.ids(composed.order_by.iter().map(|e| e.raw())),
                    o.n(composed.frame.map(Id::raw)),
                    prov(composed.partition_provenance.as_ref()),
                    prov(composed.ordering_provenance.as_ref()),
                    prov(composed.frame_provenance.as_ref()),
                    o.n(Some(composed.target_template.declaration.raw()))
                ));
                let result =
                    w::resolve_composed_named_window_use(&mut o.ast, &composed, &identity, &policy);
                let Some(use_) = o.step(&format!("RU {label}"), result) else {
                    continue;
                };
                o.lines.push(format!(
                    "RU {label} {} {} {} {}",
                    spec(o, &use_.resolved),
                    prov(Some(&use_.partition_provenance)),
                    prov(Some(&use_.ordering_provenance)),
                    prov(Some(&use_.frame_provenance))
                ));
                let result = w::_effective_named_window_expression(&mut o.ast, &use_);
                if let Some(effective) = o.step(&format!("E {label}"), result) {
                    let effective = o.ast.get(effective);
                    let effective_spec = o.ast.get(effective.spec);
                    o.lines.push(format!(
                        "E {label} {} {} {} {}",
                        o.ids(effective_spec.partition_by.iter().map(|e| e.raw())),
                        o.ids(effective_spec.order_by.iter().map(|e| e.raw())),
                        o.ast.get(effective_spec.frame).kind.value(),
                        effective.use_kind.value()
                    ));
                }
                use_.resolved.clone()
            };
            let result = w::validate_resolved_window_specification(
                &o.ast,
                &resolved,
                &identity,
                Some(&policy),
                &args,
            );
            let Some(validated) = o.step(&format!("V {label}"), result) else {
                continue;
            };
            o.lines
                .push(format!("V {label} {}", validation(o, &validated)));
            if let Validation::ValidatedWindowSpecification(validated) = &validated {
                views(o, validated);
            }
        }
    }
}

fn navigation(o: &mut Out) {
    let values = [
        None,
        Some(pietto_semantic::py::Object),
        None,
        Some(pietto_semantic::py::Object),
    ];
    for treatment in w::WindowNullTreatment::ALL {
        for direction in w::NavigationDirection::ALL {
            let mut picks = Vec::new();
            for position in 0..4 {
                for offset in 0..4 {
                    picks.push(py_opt(
                        w::navigation_candidate_position(
                            &values, position, *direction, offset, *treatment,
                        )
                        .expect("a navigation pick"),
                    ));
                }
            }
            o.lines.push(format!(
                "NAV {} {} {}",
                treatment.value(),
                direction.value(),
                picks.join(" ")
            ));
        }
    }
}

fn run(doc_text: &str) -> Vec<String> {
    let (ast, root) = decode_document(doc_text).expect("a pietto-ast-1 document");
    let root = root.expect("a script");
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![FieldValue::Node(root)];
    while let Some(item) = stack.pop() {
        match item {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => stack.extend(items.into_iter().rev()),
            FieldValue::Node(raw) => {
                if seen.insert(raw) {
                    order.push(raw);
                    stack.extend(ast.fields(raw).into_iter().rev().map(|(_, value)| value));
                }
            }
        }
    }
    let index = order.iter().enumerate().map(|(i, raw)| (*raw, i)).collect();
    let mut o = Out {
        ast,
        index,
        lines: Vec::new(),
    };
    for raw in order {
        let definition = match o.ast.kind(raw) {
            NodeKind::TableDef => TableDefOrQueryDef::TableDef(o.ast.cast(raw).unwrap()),
            NodeKind::QueryDef => TableDefOrQueryDef::QueryDef(o.ast.cast(raw).unwrap()),
            _ => continue,
        };
        let (named_windows, select_items) = match &definition {
            TableDefOrQueryDef::TableDef(id) => {
                let d = o.ast.get(*id);
                (!d.named_windows.is_empty(), d.select_items.clone())
            }
            TableDefOrQueryDef::QueryDef(id) => {
                let d = o.ast.get(*id);
                (!d.named_windows.is_empty(), d.select_items.clone())
            }
        };
        let has_window = select_items
            .iter()
            .any(|item| matches!(o.ast.get(*item).expression, Expr::WindowExpr(_)));
        if named_windows || has_window {
            o.lines.push(format!("DEF {}", o.n(Some(raw))));
            drive(&mut o, &definition, raw);
        }
    }
    if !o.lines.is_empty() {
        navigation(&mut o);
    }
    o.lines
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(value) => value.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no key {name:?}"))
}

#[test]
#[ignore = "needs PIETTO_WINDOW_DUMP from tools/oracle-dumps/dump_windows.py"]
fn window_semantics_matches_the_oracle() {
    let path = std::env::var("PIETTO_WINDOW_DUMP").expect("PIETTO_WINDOW_DUMP");
    compare(&std::fs::read_to_string(path).expect("the dump"));
}

/// `range current row` resolves to explicit first and last peers (0.2.3's
/// `tests/test_ir_window_range.py::test_range_current_row_uses_explicit_peer_boundaries_without_comparison`):
/// the in-tree subset of the dump, `stage2/prep/l5tir2/dump_range_fixture.py` on the 0.2.3 oracle.
#[test]
fn range_current_row_fixture_matches_the_oracle() {
    compare(include_str!("fixtures/window_range_current_row.jsonl"));
}

/// Every window source that 0.2.3's `tests/test_semantic_window_*.py` parse (the
/// peer-group, frame-interval, exclusion, frame-value and navigation models those files
/// drove): the in-tree subset of the dump, `stage2/prep/l5tsem4/dump_window_fixture.py`
/// on the 0.2.3 oracle.
#[test]
fn window_test_sources_match_the_oracle() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/window_test_sources.jsonl.gz"
    );
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(std::fs::File::open(path).expect("fixture")),
        &mut text,
    )
    .expect("gunzip");
    compare(&text);
}

fn compare(dump: &str) {
    let (mut sources, mut lines, mut equal_sources, mut equal_lines) = (0, 0, 0, 0);
    let mut shown = 0;
    for line in dump.lines().filter(|line| !line.is_empty()) {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("a JSON line");
        let expected: Vec<String> = match field(&record, "lines") {
            Value::Array(items) => items.iter().map(text).collect(),
            other => panic!("not lines: {other:?}"),
        };
        let actual = run(&text(field(&record, "doc")));
        sources += 1;
        lines += expected.len();
        equal_lines += expected.iter().zip(&actual).filter(|(a, b)| a == b).count();
        if actual == expected {
            equal_sources += 1;
        } else if shown < 5 {
            shown += 1;
            let at = expected
                .iter()
                .zip(&actual)
                .position(|(a, b)| a != b)
                .unwrap_or(expected.len().min(actual.len()));
            println!(
                "DIFF {} line {at}:\n  oracle: {:?}\n  rust:   {:?}",
                text(field(&record, "source")),
                expected.get(at),
                actual.get(at)
            );
        }
    }
    println!(
        "window_semantics: {equal_sources}/{sources} sources equal, {equal_lines}/{lines} lines"
    );
    assert_eq!(equal_sources, sources);
}
