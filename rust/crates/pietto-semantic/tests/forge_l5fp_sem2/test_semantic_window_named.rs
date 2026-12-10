//! `tests/test_semantic_window_named.py`: forged named-window carriers
//! (`replace(...)` of occurrences, base resolutions, templates, composed and
//! resolved uses; grafted AST nodes) and the six `port-crate` rows l5tsem4
//! left in place. Python's object identity (`is`) is the arena `Id` (AST
//! nodes) or `Arc::ptr_eq` (carriers); "equal but distinct" AST clones are
//! new nodes whose fields equal the original's.

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AuthoredWindowFrameExclusion, Definition, Expr, Id, NodeId, OrderItem, QueryDef, Script,
    Span, WindowExpr, WindowFrameUnit, WindowUseKind,
};
use pietto_semantic::py::{
    ComposedNamedWindowUseOrNamedWindowUseResolutionFailure as ComposedOrFailure,
    NamedWindowOccurrenceOrWindowUseOccurrence as Owner,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure as NamespaceOrFailure,
    TableDefOrQueryDef,
};
use pietto_semantic::semantic::window_semantics::{
    self as w, ComposedNamedWindowUse, NamedWindowBaseResolution, NamedWindowComponentKind as K,
    NamedWindowComponentProvenance, NamedWindowOccurrence, ResolvedNamedWindowNamespace,
    ResolvedNamedWindowTemplate, ResolvedNamedWindowUse, WindowComponentOrigin as O,
    WindowFrameApplicability, WindowFunctionFramePolicyKind, WindowUseOccurrence,
};
use pyvalue::{PyError, PyStr};

use crate::forge;
use crate::{assert_py_err, replace};

const PREFIX: &str = "shape Row:\n    id: Int\n    account_id: Int\n    value: Int\nsource rows: Row = postgres.table(\"rows\")\n";
const PATH: &str = "slice8.pietto";

type Template = Arc<ResolvedNamedWindowTemplate>;
type Composed = Arc<ComposedNamedWindowUse>;
type Namespace = Arc<ResolvedNamedWindowNamespace>;

/// `_parse(source)`.
fn parse(source: &str) -> (Ast, Id<Script>) {
    forge::parse(&format!("{PREFIX}{source}"), PATH)
}

/// `_query(script, name)`.
fn query(ast: &Ast, script: Id<Script>, name: &str) -> Id<QueryDef> {
    (ast.get(script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::QueryDef(query) if ast.get(*query).name == name => Some(*query),
            _ => None,
        })
        .expect(name)
}

fn query_of(definition: &TableDefOrQueryDef) -> Id<QueryDef> {
    match definition {
        TableDefOrQueryDef::QueryDef(query) => *query,
        other => panic!("not a query: {other:?}"),
    }
}

/// `_namespace(query)`.
fn namespace(ast: &Ast, query: Id<QueryDef>) -> Namespace {
    match w::resolve_named_window_namespace(ast, &TableDefOrQueryDef::QueryDef(query)).unwrap() {
        NamespaceOrFailure::ResolvedNamedWindowNamespace(namespace) => namespace,
        other => panic!("{other:?}"),
    }
}

/// `namespace.template_for_name(name)`, present.
fn template(ast: &Ast, namespace: &Namespace, name: &str) -> Template {
    namespace.template_for_name(ast, name).expect(name)
}

/// `compose_named_window_use(namespace, _window(query, ordinal), selected_output_ordinal=ordinal)`.
fn compose(ast: &Ast, namespace: &Namespace, expression: Id<WindowExpr>, ordinal: i64) -> Composed {
    match w::compose_named_window_use(ast, namespace, expression, ordinal).unwrap() {
        ComposedOrFailure::ComposedNamedWindowUse(composed) => composed,
        other => panic!("{other:?}"),
    }
}

/// The `ordinal`th select item's window of `query`, composed.
fn compose_at(ast: &Ast, namespace: &Namespace, query: Id<QueryDef>, ordinal: usize) -> Composed {
    let expression = forge::select_window(ast, query, ordinal);
    compose(ast, namespace, expression, ordinal as i64)
}

/// `_resolve_use(composed, applicability)`.
fn resolve_use(
    ast: &mut Ast,
    composed: &Composed,
    applicability: WindowFrameApplicability,
) -> Arc<ResolvedNamedWindowUse> {
    let identity = Arc::new(ast.get(composed.expression).identity.clone());
    let kind = if applicability == WindowFrameApplicability::Applicable {
        WindowFunctionFramePolicyKind::FrameSensitive
    } else {
        WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden
    };
    let policy = forge::policy(&identity, kind);
    w::resolve_composed_named_window_use(ast, composed, &identity, &policy).unwrap()
}

fn named(occurrence: &Arc<NamedWindowOccurrence>) -> Owner {
    Owner::NamedWindowOccurrence(occurrence.clone())
}

fn used(occurrence: &Arc<WindowUseOccurrence>) -> Owner {
    Owner::WindowUseOccurrence(occurrence.clone())
}

/// `NamedWindowComponentProvenance(component=, origin=, source=)`.
fn provenance(
    component: K,
    origin: O,
    source: Option<Owner>,
) -> Arc<NamedWindowComponentProvenance> {
    let value = NamedWindowComponentProvenance {
        component,
        origin,
        source,
    };
    value.__post_init__().unwrap();
    Arc::new(value)
}

/// `NamedWindowBaseResolution(owner=, reference=, target_declaration=target.declaration, target=target.occurrence)`.
fn base_resolution(
    ast: &Ast,
    owner: Owner,
    reference: Id<pietto_ast::ast_nodes::NamedWindowReference>,
    target: &Template,
) -> Result<Arc<NamedWindowBaseResolution>, PyError> {
    let value = NamedWindowBaseResolution {
        owner,
        reference,
        target_declaration: target.declaration,
        target: target.occurrence.clone(),
    };
    value.__post_init__(ast).map(|()| Arc::new(value))
}

/// `replace(span, path=path)`.
fn with_path(span: &Span, path: Option<&str>) -> Span {
    Span {
        path: path.map(|path| Arc::new(PyStr::from(path))),
        ..span.clone()
    }
}

/// `replace(node)`: an equal node of a new identity.
fn clone_node(ast: &mut Ast, raw: NodeId) -> NodeId {
    let span = ast.node(raw).span().expect("a spanned node").clone();
    ast.replace_span(raw, span).unwrap()
}

/// Python's dataclass equality of two nodes whose children are shared.
fn equal_nodes(ast: &Ast, left: NodeId, right: NodeId) -> bool {
    format!("{:?}", ast.node(left)) == format!("{:?}", ast.node(right))
}

/// `replace(definition, select_items=...)` with item `index` holding `expression`.
fn with_select_expression(
    ast: &mut Ast,
    definition: Id<QueryDef>,
    index: usize,
    expression: Id<WindowExpr>,
) -> Id<QueryDef> {
    let mut item = ast.get(ast.get(definition).select_items[index]).clone();
    item.expression = Expr::WindowExpr(expression);
    let item = forge::push(ast, item).unwrap();
    let mut query = ast.get(definition).clone();
    query.select_items[index] = item;
    forge::push(ast, query).unwrap()
}

struct Adversarial {
    ast: Ast,
    namespace: Namespace,
    other: Namespace,
    a: Template,
    b: Template,
    framed: Template,
    other_a: Template,
    direct: Composed,
    partitioned: Composed,
    local_frame: Composed,
    inherited_frame: Composed,
}

/// `_adversarial_state()`.
fn adversarial_state() -> Adversarial {
    let (ast, script) = parse(concat!(
        "query binding:\n",
        "    from rows\n",
        "    let a = window(\n",
        "        order by\n",
        "            id)\n",
        "    let b = window(\n",
        "        order by\n",
        "            id)\n",
        "    let framed = window a(\n",
        "        groups current row exclude ties)\n",
        "    select:\n",
        "        direct = row_number() window a\n",
        "        partitioned = row_number() window a(\n",
        "            partition by\n",
        "                account_id)\n",
        "        local_frame = row_number() window a(\n",
        "            rows current row)\n",
        "        inherited_frame = row_number() window framed\n",
        "query other:\n",
        "    from rows\n",
        "    let a = window(\n",
        "        order by\n",
        "            id)\n",
        "    select:\n",
        "        id\n",
    ));
    let binding_query = query(&ast, script, "binding");
    let binding = namespace(&ast, binding_query);
    let other = namespace(&ast, query(&ast, script, "other"));
    let [direct, partitioned, local_frame, inherited_frame] =
        [0, 1, 2, 3].map(|position| compose_at(&ast, &binding, binding_query, position));
    Adversarial {
        a: template(&ast, &binding, "a"),
        b: template(&ast, &binding, "b"),
        framed: template(&ast, &binding, "framed"),
        other_a: template(&ast, &other, "a"),
        ast,
        namespace: binding,
        other,
        direct,
        partitioned,
        local_frame,
        inherited_frame,
    }
}

/// A carrier of component provenance: a template, a composed use or a resolved use.
#[derive(Clone)]
enum Carrier {
    Template(Template),
    Composed(Composed),
    Resolved(Arc<ResolvedNamedWindowUse>),
}

impl Carrier {
    /// `getattr(carrier, field)` of the slot `kind`.
    fn slot(&self, kind: K) -> Arc<NamedWindowComponentProvenance> {
        let (partition, ordering, frame) = match self {
            Self::Template(t) => (
                t.partition_provenance.clone(),
                t.ordering_provenance.clone(),
                t.frame_provenance.clone(),
            ),
            Self::Composed(c) => (
                c.partition_provenance.clone(),
                c.ordering_provenance.clone(),
                c.frame_provenance.clone(),
            ),
            Self::Resolved(r) => (
                Some(r.partition_provenance.clone()),
                Some(r.ordering_provenance.clone()),
                Some(r.frame_provenance.clone()),
            ),
        };
        match kind {
            K::Partition => partition,
            K::Order => ordering,
            K::Frame => frame,
        }
        .expect("a present slot")
    }

    /// `replace(carrier, **{field: provenance})`.
    fn with_slot(
        &self,
        ast: &Ast,
        kind: K,
        provenance: Arc<NamedWindowComponentProvenance>,
    ) -> Result<(), PyError> {
        let some = Some(provenance.clone());
        match (self, kind) {
            (Self::Template(t), K::Partition) => {
                replace!(**t, partition_provenance = some; ast).map(drop)
            }
            (Self::Template(t), K::Order) => {
                replace!(**t, ordering_provenance = some; ast).map(drop)
            }
            (Self::Template(t), K::Frame) => replace!(**t, frame_provenance = some; ast).map(drop),
            (Self::Composed(c), K::Partition) => {
                replace!(**c, partition_provenance = some; ast).map(drop)
            }
            (Self::Composed(c), K::Order) => {
                replace!(**c, ordering_provenance = some; ast).map(drop)
            }
            (Self::Composed(c), K::Frame) => replace!(**c, frame_provenance = some; ast).map(drop),
            (Self::Resolved(r), K::Partition) => {
                replace!(**r, partition_provenance = provenance; ast).map(drop)
            }
            (Self::Resolved(r), K::Order) => {
                replace!(**r, ordering_provenance = provenance; ast).map(drop)
            }
            (Self::Resolved(r), K::Frame) => {
                replace!(**r, frame_provenance = provenance; ast).map(drop)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Layer {
    Template,
    ComposedUse,
    ResolvedUse,
}

struct CarrierMatrix {
    ast: Ast,
    namespace: Namespace,
    inherited: Composed,
    rows: Vec<((Layer, K, O), Carrier)>,
}

/// `_provenance_carrier_matrix()`.
fn provenance_carrier_matrix() -> CarrierMatrix {
    let (mut ast, script) = parse(concat!(
        "query provenance_matrix:\n",
        "    from rows\n",
        "    let empty = window()\n",
        "    let partitioned = window(\n",
        "        partition by\n",
        "            account_id)\n",
        "    let ordered = window partitioned(\n",
        "        order by\n",
        "            id)\n",
        "    let all = window ordered(\n",
        "        rows current row)\n",
        "    let inherited_all = window all\n",
        "    select:\n",
        "        inherited = row_number() window all\n",
        "        local_partition = row_number() window empty(\n",
        "            partition by\n",
        "                account_id)\n",
        "        local_order = row_number() window empty(\n",
        "            order by\n",
        "                id)\n",
        "        local_frame = row_number() window empty(\n",
        "            rows current row)\n",
        "        defaults = row_number() window empty\n",
    ));
    let query = query(&ast, script, "provenance_matrix");
    let namespace = namespace(&ast, query);
    let [partitioned, ordered, all, inherited_all] =
        ["partitioned", "ordered", "all", "inherited_all"]
            .map(|name| Carrier::Template(template(&ast, &namespace, name)));
    let [
        inherited,
        local_partition,
        local_order,
        local_frame,
        defaults,
    ] = [0, 1, 2, 3, 4].map(|position| compose_at(&ast, &namespace, query, position));
    let applicable = WindowFrameApplicability::Applicable;
    let mut resolved = |composed: &Composed, applicability| {
        Carrier::Resolved(resolve_use(&mut ast, composed, applicability))
    };
    let resolved_inherited = resolved(&inherited, applicable);
    let resolved_local_partition = resolved(&local_partition, applicable);
    let resolved_local_order = resolved(&local_order, applicable);
    let resolved_local_frame = resolved(&local_frame, applicable);
    let resolved_defaults = resolved(&defaults, applicable);
    let resolved_not_applicable = resolved(&defaults, WindowFrameApplicability::NotApplicable);
    let c = |composed: &Composed| Carrier::Composed(composed.clone());
    use Layer::{ComposedUse as U, ResolvedUse as R, Template as T};
    let rows = vec![
        ((T, K::Partition, O::LocallyAuthored), partitioned),
        ((T, K::Order, O::LocallyAuthored), ordered.clone()),
        ((T, K::Frame, O::LocallyAuthored), all.clone()),
        ((T, K::Partition, O::Inherited), ordered),
        ((T, K::Order, O::Inherited), all),
        ((T, K::Frame, O::Inherited), inherited_all),
        ((U, K::Partition, O::LocallyAuthored), c(&local_partition)),
        ((U, K::Order, O::LocallyAuthored), c(&local_order)),
        ((U, K::Frame, O::LocallyAuthored), c(&local_frame)),
        ((U, K::Partition, O::Inherited), c(&inherited)),
        ((U, K::Order, O::Inherited), c(&inherited)),
        ((U, K::Frame, O::Inherited), c(&inherited)),
        (
            (R, K::Partition, O::LocallyAuthored),
            resolved_local_partition,
        ),
        ((R, K::Order, O::LocallyAuthored), resolved_local_order),
        ((R, K::Frame, O::LocallyAuthored), resolved_local_frame),
        ((R, K::Partition, O::Inherited), resolved_inherited.clone()),
        ((R, K::Order, O::Inherited), resolved_inherited.clone()),
        ((R, K::Frame, O::Inherited), resolved_inherited),
        (
            (R, K::Partition, O::EffectiveDefault),
            resolved_defaults.clone(),
        ),
        (
            (R, K::Order, O::EffectiveDefault),
            resolved_defaults.clone(),
        ),
        ((R, K::Frame, O::EffectiveDefault), resolved_defaults),
        ((R, K::Frame, O::NotApplicable), resolved_not_applicable),
    ];
    CarrierMatrix {
        ast,
        namespace,
        inherited,
        rows,
    }
}

/// `EXPECTED_PROVENANCE_ORIGIN_MATRIX`.
const EXPECTED_PROVENANCE_ORIGIN_MATRIX: [(Layer, K, &[O]); 9] = [
    (
        Layer::Template,
        K::Partition,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::Template,
        K::Order,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::Template,
        K::Frame,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::ComposedUse,
        K::Partition,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::ComposedUse,
        K::Order,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::ComposedUse,
        K::Frame,
        &[O::LocallyAuthored, O::Inherited],
    ),
    (
        Layer::ResolvedUse,
        K::Partition,
        &[O::LocallyAuthored, O::Inherited, O::EffectiveDefault],
    ),
    (
        Layer::ResolvedUse,
        K::Order,
        &[O::LocallyAuthored, O::Inherited, O::EffectiveDefault],
    ),
    (
        Layer::ResolvedUse,
        K::Frame,
        &[
            O::LocallyAuthored,
            O::Inherited,
            O::EffectiveDefault,
            O::NotApplicable,
        ],
    ),
];

/// `CROSS_SLOT_KIND_MATRIX`.
const CROSS_SLOT_KIND_MATRIX: [(K, K); 6] = [
    (K::Partition, K::Order),
    (K::Partition, K::Frame),
    (K::Order, K::Partition),
    (K::Order, K::Frame),
    (K::Frame, K::Partition),
    (K::Frame, K::Order),
];

/// tests/test_semantic_window_named.py::test_defaults_follow_template_and_use_composition_without_false_conflicts
#[test]
fn test_defaults_follow_template_and_use_composition_without_false_conflicts() {
    let (mut ast, script) = parse(concat!(
        "query defaults:\n",
        "    from rows\n",
        "    let root = window()\n",
        "    let filled = window root(\n",
        "        partition by\n",
        "            account_id\n",
        "        order by\n",
        "            id\n",
        "        rows current row exclude current row)\n",
        "    select:\n",
        "        result = row_number() window filled\n",
    ));
    let query = query(&ast, script, "defaults");
    let namespace = namespace(&ast, query);
    assert!(
        template(&ast, &namespace, "root")
            .component_kinds()
            .is_empty()
    );
    assert_eq!(
        template(&ast, &namespace, "filled").component_kinds(),
        K::ALL.iter().copied().collect()
    );
    let composed = compose_at(&ast, &namespace, query, 0);
    let resolved = resolve_use(&mut ast, &composed, WindowFrameApplicability::Applicable);
    assert_eq!(resolved.resolved.frame.origin, O::Inherited);
    assert_eq!(resolved.frame_provenance.origin, O::Inherited);
}

/// tests/test_semantic_window_named.py::test_one_template_resolves_under_distinct_policies_without_mutation
#[test]
fn test_one_template_resolves_under_distinct_policies_without_mutation() {
    let (mut ast, script) = parse(concat!(
        "query policies:\n",
        "    from rows\n",
        "    let ordered = window(\n",
        "        order by\n",
        "            id)\n",
        "    select:\n",
        "        result = row_number() window ordered\n",
    ));
    let query = query(&ast, script, "policies");
    let namespace = namespace(&ast, query);
    let template = template(&ast, &namespace, "ordered");
    assert_eq!(template.frame, None);
    let composed = compose_at(&ast, &namespace, query, 0);
    let absent = resolve_use(&mut ast, &composed, WindowFrameApplicability::NotApplicable);
    let defaulted = resolve_use(&mut ast, &composed, WindowFrameApplicability::Applicable);
    assert_eq!(absent.resolved.frame.origin, O::NotApplicable);
    assert_eq!(defaulted.resolved.frame.origin, O::EffectiveDefault);
    assert_eq!(defaulted.resolved.ordering_origin, O::Inherited);
    assert_eq!(template.frame, None);
}

fn source_is(
    provenance: Option<&Arc<NamedWindowComponentProvenance>>,
    occurrence: &Arc<NamedWindowOccurrence>,
) -> bool {
    matches!(
        provenance.and_then(|provenance| provenance.source.as_ref()),
        Some(Owner::NamedWindowOccurrence(source)) if Arc::ptr_eq(source, occurrence)
    )
}

/// tests/test_semantic_window_named.py::test_direct_provenance_reconstructs_multi_hop_component_chain
#[test]
fn test_direct_provenance_reconstructs_multi_hop_component_chain() {
    let (mut ast, script) = parse(concat!(
        "query provenance:\n",
        "    from rows\n",
        "    let a = window(\n",
        "        order by\n",
        "            id)\n",
        "    let b = window a(\n",
        "        partition by\n",
        "            account_id)\n",
        "    let c = window b(\n",
        "        rows current row)\n",
        "    select:\n",
        "        result = row_number() window c\n",
    ));
    let query = query(&ast, script, "provenance");
    let namespace = namespace(&ast, query);
    let [a, b, c] = ["a", "b", "c"].map(|name| template(&ast, &namespace, name));
    assert!(source_is(b.ordering_provenance.as_ref(), &a.occurrence));
    assert!(source_is(c.ordering_provenance.as_ref(), &b.occurrence));
    let composed = compose_at(&ast, &namespace, query, 0);
    assert!(source_is(
        composed.partition_provenance.as_ref(),
        &c.occurrence
    ));
    assert!(source_is(
        composed.ordering_provenance.as_ref(),
        &c.occurrence
    ));
    assert!(source_is(composed.frame_provenance.as_ref(), &c.occurrence));
    let reversed: Vec<_> = namespace.resolution_order.iter().rev().cloned().collect();
    assert_py_err!(
        replace!(*namespace, resolution_order = reversed; &ast),
        ValueError,
        "place every base first"
    );
    assert_py_err!(
        replace!(*composed, order_by = vec![]; &ast),
        ValueError,
        "components must match exact composition"
    );
    let resolved = resolve_use(&mut ast, &composed, WindowFrameApplicability::Applicable);
    assert_py_err!(
        replace!(*resolved, ordering_provenance = resolved.partition_provenance.clone(); &ast),
        ValueError,
        "ordering provenance must survive"
    );
}

/// tests/test_semantic_window_named.py::test_direct_and_extended_uses_remain_distinct_when_effective_frames_match
#[test]
fn test_direct_and_extended_uses_remain_distinct_when_effective_frames_match() {
    let (mut ast, script) = parse(concat!(
        "query uses:\n",
        "    from rows\n",
        "    let base = window(\n",
        "        order by\n",
        "            id)\n",
        "    select:\n",
        "        direct = row_number() window base\n",
        "        extended = row_number() window base(\n",
        "            range between unbounded preceding and current row exclude no others)\n",
    ));
    let query = query(&ast, script, "uses");
    let namespace = namespace(&ast, query);
    let direct = compose_at(&ast, &namespace, query, 0);
    let extended = compose_at(&ast, &namespace, query, 1);
    assert_ne!(direct.occurrence, extended.occurrence);
    assert_eq!(direct.occurrence.kind, WindowUseKind::NamedDirect);
    assert_eq!(extended.occurrence.kind, WindowUseKind::NamedExtended);
    let direct_resolved = resolve_use(&mut ast, &direct, WindowFrameApplicability::Applicable);
    let extended_resolved = resolve_use(&mut ast, &extended, WindowFrameApplicability::Applicable);
    let shape = |frame: &w::ResolvedWindowFrame| {
        (
            frame.unit,
            frame.start.map(|bound| forge::bound_value(&ast, bound)),
            frame.end.map(|bound| forge::bound_value(&ast, bound)),
            frame.exclusion,
        )
    };
    assert_eq!(
        shape(&direct_resolved.resolved.frame),
        shape(&extended_resolved.resolved.frame)
    );
    assert_eq!(direct_resolved.frame_provenance.origin, O::EffectiveDefault);
    assert_eq!(
        extended_resolved.frame_provenance.origin,
        O::LocallyAuthored
    );
}

/// tests/test_semantic_window_named.py::test_inherited_explicit_frame_reaches_existing_function_policy
#[test]
fn test_inherited_explicit_frame_reaches_existing_function_policy() {
    let (mut ast, script, result) = forge::analyze(
        &format!(
            "{PREFIX}{}",
            concat!(
                "query framed:\n",
                "    from rows\n",
                "    let framed_window = window(\n",
                "        order by\n",
                "            id\n",
                "        groups current row exclude ties)\n",
                "    select:\n",
                "        result = row_number() window framed_window\n",
            )
        ),
        PATH,
    );
    assert_eq!(
        (result.diagnostics.iter())
            .map(|item| (item.code.as_str(), item.message.as_str().unwrap()))
            .collect::<Vec<_>>(),
        [(
            "PIE-S2104",
            "Invalid window frame for function row_number: explicit GROUPS frame is not allowed"
        )]
    );
    let query = query(&ast, script, "framed");
    let namespace = namespace(&ast, query);
    let template = template(&ast, &namespace, "framed_window");
    let frame = template.frame.expect("an explicit frame");
    assert_eq!(ast.get(frame).unit, Some(WindowFrameUnit::Groups));
    assert_eq!(ast.get(frame).exclusion, AuthoredWindowFrameExclusion::Ties);
    let composed = compose_at(&ast, &namespace, query, 0);
    let resolved = resolve_use(&mut ast, &composed, WindowFrameApplicability::Applicable);
    assert_eq!(resolved.resolved.frame.authored, frame);
    assert_eq!(resolved.resolved.frame.origin, O::Inherited);
}

/// tests/test_semantic_window_named.py::test_reference_spelling_cannot_target_another_declaration
#[test]
fn test_reference_spelling_cannot_target_another_declaration() {
    let s = adversarial_state();
    assert_py_err!(
        base_resolution(
            &s.ast,
            used(&s.direct.occurrence),
            s.direct.base.reference,
            &s.b
        ),
        ValueError,
        "spelling must match"
    );
}

/// tests/test_semantic_window_named.py::test_same_spelling_in_another_query_block_cannot_cross_bind
#[test]
fn test_same_spelling_in_another_query_block_cannot_cross_bind() {
    let s = adversarial_state();
    assert_py_err!(
        base_resolution(
            &s.ast,
            used(&s.direct.occurrence),
            s.direct.base.reference,
            &s.other_a
        ),
        ValueError,
        "owners must match"
    );
}

/// tests/test_semantic_window_named.py::test_reference_owner_and_target_owner_mismatch_rejects
#[test]
fn test_reference_owner_and_target_owner_mismatch_rejects() {
    let s = adversarial_state();
    let foreign_owner = replace!(
        *s.direct.occurrence,
        query_block = s.other.query_block.clone()
    )
    .unwrap();
    assert_py_err!(
        base_resolution(&s.ast, used(&foreign_owner), s.direct.base.reference, &s.a),
        ValueError,
        "owners must match"
    );
}

/// tests/test_semantic_window_named.py::test_use_occurrence_and_target_template_mismatch_rejects
#[test]
fn test_use_occurrence_and_target_template_mismatch_rejects() {
    let s = adversarial_state();
    assert_py_err!(
        replace!(*s.direct, target_template = s.b.clone(); &s.ast),
        ValueError,
        "base evidence must be exact"
    );
}

fn order_names(ast: &Ast, items: &[Id<OrderItem>]) -> Vec<(String, Option<String>)> {
    (items.iter())
        .map(|item| {
            let item = ast.get(*item);
            match item.expression {
                Expr::NameExpr(name) => (ast.get(name).name.clone(), item.direction.clone()),
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

/// tests/test_semantic_window_named.py::test_semantically_equivalent_declaration_cannot_substitute_for_bound_target
#[test]
fn test_semantically_equivalent_declaration_cannot_substitute_for_bound_target() {
    let mut s = adversarial_state();
    assert_eq!(
        order_names(&s.ast, &s.direct.target_template.order_by),
        order_names(&s.ast, &s.b.order_by)
    );
    let mut reference = s.ast.get(s.direct.base.reference).clone();
    reference.name = "b".to_owned();
    let reference_to_b = forge::push(&mut s.ast, reference).unwrap();
    let valid_b_binding =
        base_resolution(&s.ast, used(&s.direct.occurrence), reference_to_b, &s.b).unwrap();
    assert_py_err!(
        replace!(*s.direct, base = valid_b_binding, target_template = s.b.clone(); &s.ast),
        ValueError,
        "base evidence must be exact"
    );
}

/// tests/test_semantic_window_named.py::test_occurrence_source_and_use_kind_must_be_exact
///
/// The `kind=direct.occurrence.kind.value` retype (`TypeError`) is
/// type-enforced: `WindowUseOccurrence.kind: WindowUseKind`.
#[test]
fn test_occurrence_source_and_use_kind_must_be_exact() {
    let s = adversarial_state();
    let block = &s.namespace.query_block;
    assert_py_err!(
        replace!(
            **block,
            source_id = PyStr::from("forged"),
            span = with_path(&block.span, None)
        ),
        ValueError,
        "span path or relation name"
    );
}

/// tests/test_semantic_window_named.py::test_file_backed_owner_rejects_missing_or_foreign_child_paths
#[test]
fn test_file_backed_owner_rejects_missing_or_foreign_child_paths() {
    for path in [None, Some("other.pietto")] {
        let mut s = adversarial_state();
        let a = &s.a.occurrence;
        assert_py_err!(
            replace!(**a, span = with_path(&a.span, path)),
            ValueError,
            "span path must match"
        );
        let occurrence = &s.direct.occurrence;
        assert_py_err!(
            replace!(**occurrence, span = with_path(&occurrence.span, path)),
            ValueError,
            "span path must match"
        );
        let source = (s.direct.ordering_provenance.as_ref())
            .and_then(|provenance| provenance.source.clone())
            .expect("an ordering source");
        let forged = match &source {
            Owner::NamedWindowOccurrence(o) => {
                replace!(**o, span = with_path(&o.span, path)).map(drop)
            }
            Owner::WindowUseOccurrence(o) => {
                replace!(**o, span = with_path(&o.span, path)).map(drop)
            }
        };
        assert_py_err!(forged, ValueError, "span path must match");
        let reference = s.direct.base.reference;
        let span = with_path(&s.ast.get(reference).span, path);
        let raw = s.ast.replace_span(reference.raw(), span).unwrap();
        let reference = s.ast.cast(raw).unwrap();
        assert_py_err!(
            replace!(*s.direct.base, reference = reference; &s.ast),
            ValueError,
            "belong to its owner block"
        );
    }
}

/// tests/test_semantic_window_named.py::test_in_memory_owner_accepts_exact_children_but_rejects_another_block
#[test]
fn test_in_memory_owner_accepts_exact_children_but_rejects_another_block() {
    let parsed = pietto_syntax::parser_api::parse_source(
        &format!(
            "{PREFIX}{}",
            concat!(
                "query first:\n",
                "    from rows\n",
                "    let shared = window(\n",
                "        order by\n",
                "            id)\n",
                "    select:\n",
                "        result = row_number() window shared\n",
                "query second:\n",
                "    from rows\n",
                "    let shared = window(\n",
                "        order by\n",
                "            id)\n",
                "    select:\n",
                "        id\n",
            )
        ),
        None,
    );
    assert!(parsed.diagnostics.is_empty());
    let (ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
    let first_query = query(&ast, script, "first");
    let first_namespace = namespace(&ast, first_query);
    let first_use = compose_at(&ast, &first_namespace, first_query, 0);
    assert_eq!(first_use.occurrence.query_block.span.path, None);
    assert_eq!(first_use.occurrence.span.path, None);
    assert_eq!(ast.get(first_use.base.reference).span.path, None);
    let other = template(
        &ast,
        &namespace(&ast, query(&ast, script, "second")),
        "shared",
    );
    assert_py_err!(
        base_resolution(
            &ast,
            used(&first_use.occurrence),
            first_use.base.reference,
            &other
        ),
        ValueError,
        "owners must match"
    );
}

/// tests/test_semantic_window_named.py::test_unresolved_references_still_require_the_exact_file_owner
#[test]
fn test_unresolved_references_still_require_the_exact_file_owner() {
    let mut s = adversarial_state();
    let ast = &mut s.ast;
    let definition = query_of(&s.namespace.definition);
    let mut reference = ast.get(s.direct.base.reference).clone();
    reference.name = "missing".to_owned();
    reference.span = with_path(&reference.span, None);
    let missing_use_reference = forge::push(ast, reference).unwrap();
    let mut expression = ast.get(s.direct.expression).clone();
    expression.base = Some(missing_use_reference);
    let missing_use = forge::push(ast, expression).unwrap();
    let forged = with_select_expression(ast, definition, 0, missing_use);
    let use_namespace = namespace(ast, forged);
    assert_py_err!(
        w::compose_named_window_use(ast, &use_namespace, missing_use, 0),
        ValueError,
        "belong to its owner block"
    );

    let mut declaration = ast.get(s.framed.declaration).clone();
    let mut base = ast
        .get(declaration.base.expect("a based declaration"))
        .clone();
    base.name = "missing".to_owned();
    base.span = with_path(&base.span, None);
    declaration.base = Some(forge::push(ast, base).unwrap());
    let missing_declaration = forge::push(ast, declaration).unwrap();
    let mut query = ast.get(definition).clone();
    for item in &mut query.named_windows {
        if *item == s.framed.declaration {
            *item = missing_declaration;
        }
    }
    let forged = forge::push(ast, query).unwrap();
    assert_py_err!(
        w::resolve_named_window_namespace(ast, &TableDefOrQueryDef::QueryDef(forged)),
        ValueError,
        "belong to its owner block"
    );
}

/// tests/test_semantic_window_named.py::test_not_applicable_provenance_is_frame_only
#[test]
fn test_not_applicable_provenance_is_frame_only() {
    let forged = NamedWindowComponentProvenance {
        component: K::Partition,
        origin: O::NotApplicable,
        source: None,
    };
    assert_py_err!(
        forged.__post_init__(),
        ValueError,
        "requires a frame component"
    );
}

/// tests/test_semantic_window_named.py::test_equal_cloned_template_is_not_namespace_authority
///
/// `replace(declaration)` is a new node with equal fields; the cloned
/// template equals the namespace's but for that identity.
#[test]
fn test_equal_cloned_template_is_not_namespace_authority() {
    let mut s = adversarial_state();
    let target = s.direct.target_template.clone();
    let raw = clone_node(&mut s.ast, target.declaration.raw());
    let declaration = s.ast.cast(raw).unwrap();
    assert!(equal_nodes(
        &s.ast,
        declaration.raw(),
        target.declaration.raw()
    ));
    let cloned_template = replace!(*target, declaration = declaration; &s.ast).unwrap();
    let cloned_base = replace!(*s.direct.base, target_declaration = declaration; &s.ast).unwrap();
    assert_eq!(
        replace!(@set *cloned_template, declaration = target.declaration),
        *target
    );
    assert!(!Arc::ptr_eq(&cloned_template, &target));
    assert_py_err!(
        replace!(*s.direct, target_template = cloned_template, base = cloned_base; &s.ast),
        ValueError,
        "target its exact namespace"
    );
}

/// tests/test_semantic_window_named.py::test_direct_carrier_construction_cannot_bypass_component_conflicts
#[test]
fn test_direct_carrier_construction_cannot_bypass_component_conflicts() {
    let CarrierMatrix {
        mut ast,
        namespace: matrix_namespace,
        inherited,
        ..
    } = provenance_carrier_matrix();
    let partitioned = template(&ast, &matrix_namespace, "partitioned");
    let ordered = template(&ast, &matrix_namespace, "ordered");
    let mut declaration = ast.get(ordered.declaration).clone();
    declaration.spec = ast.get(partitioned.declaration).spec;
    let conflicting_declaration = forge::push(&mut ast, declaration).unwrap();
    let conflicting = ast.get(conflicting_declaration).clone();
    let conflicting_base = replace!(
        **ordered.base.as_ref().expect("a based template"),
        reference = conflicting.base.expect("a base");
        &ast
    )
    .unwrap();
    let forged = ResolvedNamedWindowTemplate {
        declaration: conflicting_declaration,
        occurrence: ordered.occurrence.clone(),
        base: Some(conflicting_base),
        base_template: Some(partitioned.clone()),
        partition_by: ast
            .get(conflicting.spec.expect("a spec"))
            .partition_by
            .clone(),
        order_by: vec![],
        frame: None,
        partition_provenance: Some(provenance(
            K::Partition,
            O::LocallyAuthored,
            Some(named(&ordered.occurrence)),
        )),
        ordering_provenance: None,
        frame_provenance: None,
    };
    assert_py_err!(
        forged.__post_init__(&ast),
        ValueError,
        "cannot be local and inherited"
    );

    let window = ast.get(inherited.expression).clone();
    let mut spec = ast.get(window.spec).clone();
    spec.partition_by = inherited.partition_by.clone();
    let spec = forge::push(&mut ast, spec).unwrap();
    let mut expression = window.clone();
    expression.spec = spec;
    expression.use_kind = WindowUseKind::NamedExtended;
    let conflicting_expression = forge::push(&mut ast, expression).unwrap();
    let definition = query_of(&inherited.namespace.definition);
    let definition = with_select_expression(&mut ast, definition, 0, conflicting_expression);
    let namespace = namespace(&ast, definition);
    let target = template(&ast, &namespace, "all");
    let occurrence = replace!(*inherited.occurrence, kind = WindowUseKind::NamedExtended).unwrap();
    let reference = ast.get(conflicting_expression).base.expect("a base");
    let base = base_resolution(&ast, used(&occurrence), reference, &target).unwrap();
    let forged = ComposedNamedWindowUse {
        expression: conflicting_expression,
        occurrence: occurrence.clone(),
        namespace,
        base,
        target_template: target.clone(),
        partition_by: ast.get(spec).partition_by.clone(),
        order_by: target.order_by.clone(),
        frame: target.frame,
        partition_provenance: Some(provenance(
            K::Partition,
            O::LocallyAuthored,
            Some(used(&occurrence)),
        )),
        ordering_provenance: inherited.ordering_provenance.clone(),
        frame_provenance: inherited.frame_provenance.clone(),
    };
    assert_py_err!(
        forged.__post_init__(&ast),
        ValueError,
        "cannot be local and inherited"
    );
}

/// tests/test_semantic_window_named.py::test_local_component_cannot_carry_inherited_provenance
#[test]
fn test_local_component_cannot_carry_inherited_provenance() {
    let s = adversarial_state();
    let forged = provenance(K::Partition, O::Inherited, Some(named(&s.a.occurrence)));
    assert_py_err!(
        replace!(*s.partitioned, partition_provenance = Some(forged); &s.ast),
        ValueError,
        "local use partition"
    );
}

/// tests/test_semantic_window_named.py::test_inherited_component_cannot_name_unrelated_reachable_declaration
#[test]
fn test_inherited_component_cannot_name_unrelated_reachable_declaration() {
    let s = adversarial_state();
    let forged = provenance(K::Order, O::Inherited, Some(named(&s.b.occurrence)));
    assert_py_err!(
        replace!(*s.direct, ordering_provenance = Some(forged); &s.ast),
        ValueError,
        "direct base"
    );
}

/// tests/test_semantic_window_named.py::test_inherited_component_cannot_name_cross_block_declaration
#[test]
fn test_inherited_component_cannot_name_cross_block_declaration() {
    let s = adversarial_state();
    let forged = provenance(K::Order, O::Inherited, Some(named(&s.other_a.occurrence)));
    assert_py_err!(
        replace!(*s.direct, ordering_provenance = Some(forged); &s.ast),
        ValueError,
        "direct base"
    );
}

/// tests/test_semantic_window_named.py::test_defaulted_frame_cannot_masquerade_as_explicit_origin
#[test]
fn test_defaulted_frame_cannot_masquerade_as_explicit_origin() {
    let mut s = adversarial_state();
    let resolved = resolve_use(&mut s.ast, &s.direct, WindowFrameApplicability::Applicable);
    let forged = provenance(
        K::Frame,
        O::LocallyAuthored,
        Some(used(&s.direct.occurrence)),
    );
    assert_py_err!(
        replace!(*resolved, frame_provenance = forged; &s.ast),
        ValueError,
        "frame origin must match"
    );
}

/// tests/test_semantic_window_named.py::test_explicit_local_frame_cannot_carry_inherited_origin
#[test]
fn test_explicit_local_frame_cannot_carry_inherited_origin() {
    let s = adversarial_state();
    let forged = provenance(K::Frame, O::Inherited, Some(named(&s.a.occurrence)));
    assert_py_err!(
        replace!(*s.local_frame, frame_provenance = Some(forged); &s.ast),
        ValueError,
        "local use frame"
    );
}

/// tests/test_semantic_window_named.py::test_explicit_inherited_frame_requires_exact_supplying_declaration
#[test]
fn test_explicit_inherited_frame_requires_exact_supplying_declaration() {
    let s = adversarial_state();
    let forged = provenance(K::Frame, O::Inherited, Some(named(&s.b.occurrence)));
    assert_py_err!(
        replace!(*s.inherited_frame, frame_provenance = Some(forged); &s.ast),
        ValueError,
        "direct base"
    );
}

/// tests/test_semantic_window_named.py::test_applicability_from_another_function_identity_rejects
#[test]
fn test_applicability_from_another_function_identity_rejects() {
    let mut s = adversarial_state();
    let resolved = resolve_use(
        &mut s.ast,
        &s.direct,
        WindowFrameApplicability::NotApplicable,
    );
    let other_identity = forge::identity(&[], "rank");
    let other_policy = forge::policy(
        &other_identity,
        WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden,
    );
    assert_py_err!(
        replace!(*resolved, function_identity = other_identity, function_policy = other_policy; &s.ast),
        ValueError,
        "function policy identity must match"
    );
    assert_py_err!(
        replace!(*resolved, composed = s.partitioned.clone(); &s.ast),
        ValueError,
        "exact local authored components"
    );
}

/// `replace(resolved, resolved=replace(resolved.resolved, authored=forged_authored))`.
///
/// The inner replace is the `object.__setattr__` form: Rust's own
/// `ResolvedWindowSpecification` check compares local components by node
/// identity where Python's compares the tuples by value (`!=`), so it would
/// already refuse the clone ("local ... must equal authored values"; an
/// internal-only difference, recorded in the lane's progress file).
fn with_authored(
    ast: &Ast,
    resolved: &ResolvedNamedWindowUse,
    authored: Arc<w::AuthoredWindowSpecification>,
) -> Result<Arc<ResolvedNamedWindowUse>, PyError> {
    let forged_resolved = Arc::new(replace!(@set *resolved.resolved, authored = authored));
    replace!(*resolved, resolved = forged_resolved; ast)
}

/// tests/test_semantic_window_named.py::test_equal_but_distinct_local_partition_authorship_rejects
#[test]
fn test_equal_but_distinct_local_partition_authorship_rejects() {
    let mut s = adversarial_state();
    let resolved = resolve_use(
        &mut s.ast,
        &s.partitioned,
        WindowFrameApplicability::Applicable,
    );
    let authored = resolved.resolved.authored.clone();
    let cloned: Vec<Expr> = (authored.partition_by.iter())
        .map(|item| {
            let raw = clone_node(&mut s.ast, item.raw());
            Expr::of(&s.ast, raw).unwrap()
        })
        .collect();
    assert!(!cloned.is_empty());
    for (clone, item) in cloned.iter().zip(&authored.partition_by) {
        assert!(equal_nodes(&s.ast, clone.raw(), item.raw()));
        assert_ne!(clone, item);
    }
    let forged_authored = replace!(*authored, partition_by = cloned).unwrap();
    assert_py_err!(
        with_authored(&s.ast, &resolved, forged_authored),
        ValueError,
        "exact local authored components"
    );
}

/// tests/test_semantic_window_named.py::test_equal_but_distinct_local_order_authorship_rejects
#[test]
fn test_equal_but_distinct_local_order_authorship_rejects() {
    let (mut ast, script) = parse(concat!(
        "query local_order:\n",
        "    from rows\n",
        "    let root = window()\n",
        "    select:\n",
        "        result = row_number() window root(\n",
        "            order by\n",
        "                id)\n",
    ));
    let query = query(&ast, script, "local_order");
    let namespace = namespace(&ast, query);
    let composed = compose_at(&ast, &namespace, query, 0);
    let resolved = resolve_use(&mut ast, &composed, WindowFrameApplicability::Applicable);
    let authored = resolved.resolved.authored.clone();
    let cloned: Vec<Id<OrderItem>> = (authored.order_by.iter())
        .map(|item| {
            let raw = clone_node(&mut ast, item.raw());
            ast.cast(raw).unwrap()
        })
        .collect();
    assert!(!cloned.is_empty());
    for (clone, item) in cloned.iter().zip(&authored.order_by) {
        assert!(equal_nodes(&ast, clone.raw(), item.raw()));
        assert_ne!(clone, item);
    }
    let forged_authored = replace!(*authored, order_by = cloned).unwrap();
    assert_py_err!(
        with_authored(&ast, &resolved, forged_authored),
        ValueError,
        "exact local authored components"
    );
}

/// tests/test_semantic_window_named.py::test_inherited_component_cannot_masquerade_as_local_use_provenance
#[test]
fn test_inherited_component_cannot_masquerade_as_local_use_provenance() {
    let s = adversarial_state();
    let forged = provenance(
        K::Order,
        O::LocallyAuthored,
        Some(used(&s.direct.occurrence)),
    );
    assert_py_err!(
        replace!(*s.direct, ordering_provenance = Some(forged); &s.ast),
        ValueError,
        "inherited use ordering"
    );
}

/// tests/test_semantic_window_named.py::test_explicit_frame_cannot_carry_defaulted_origin
#[test]
fn test_explicit_frame_cannot_carry_defaulted_origin() {
    let s = adversarial_state();
    let forged = provenance(K::Frame, O::EffectiveDefault, None);
    assert_py_err!(
        replace!(*s.local_frame, frame_provenance = Some(forged); &s.ast),
        ValueError,
        "local use frame"
    );
}

/// tests/test_semantic_window_named.py::test_wrong_multi_hop_node_cannot_substitute_for_direct_provenance
#[test]
fn test_wrong_multi_hop_node_cannot_substitute_for_direct_provenance() {
    let (ast, script) = parse(concat!(
        "query chain:\n",
        "    from rows\n",
        "    let a = window(\n",
        "        order by\n",
        "            id)\n",
        "    let b = window a\n",
        "    let c = window b\n",
        "    select:\n",
        "        result = row_number() window c\n",
    ));
    let query = query(&ast, script, "chain");
    let namespace = namespace(&ast, query);
    let a = template(&ast, &namespace, "a");
    let composed = compose_at(&ast, &namespace, query, 0);
    let forged = provenance(K::Order, O::Inherited, Some(named(&a.occurrence)));
    assert_py_err!(
        replace!(*composed, ordering_provenance = Some(forged); &ast),
        ValueError,
        "direct base"
    );
}

/// tests/test_semantic_window_named.py::test_use_occurrence_ordinal_must_select_the_exact_authored_expression
#[test]
fn test_use_occurrence_ordinal_must_select_the_exact_authored_expression() {
    let s = adversarial_state();
    let wrong_occurrence = replace!(*s.direct.occurrence, selected_output_ordinal = 1).unwrap();
    let wrong_base = replace!(*s.direct.base, owner = used(&wrong_occurrence); &s.ast).unwrap();
    assert_py_err!(
        replace!(*s.direct, occurrence = wrong_occurrence, base = wrong_base; &s.ast),
        ValueError,
        "base evidence must be exact"
    );
}

/// tests/test_semantic_window_named.py::test_applicability_evidence_from_another_use_with_shared_spec_rejects
#[test]
fn test_applicability_evidence_from_another_use_with_shared_spec_rejects() {
    let mut s = adversarial_state();
    let ast = &mut s.ast;
    let definition = query_of(&s.namespace.definition);
    let first_expression = forge::select_window(ast, definition, 0);
    let second_raw = ast
        .get(ast.get(definition).select_items[1])
        .expression
        .raw();
    let mut second = ast.get(first_expression).clone();
    second.span = ast.node(second_raw).span().expect("a span").clone();
    let second_expression = forge::push(ast, second).unwrap();
    let second_definition = with_select_expression(ast, definition, 1, second_expression);
    let second_namespace = namespace(ast, second_definition);
    let first = compose(ast, &second_namespace, first_expression, 0);
    let second = compose(ast, &second_namespace, second_expression, 1);
    let first_resolved = resolve_use(ast, &first, WindowFrameApplicability::Applicable);
    let second_resolved = resolve_use(ast, &second, WindowFrameApplicability::Applicable);
    assert_py_err!(
        replace!(
            *first_resolved,
            composed = second,
            partition_provenance = second_resolved.partition_provenance.clone(),
            ordering_provenance = second_resolved.ordering_provenance.clone(),
            frame_provenance = second_resolved.frame_provenance.clone();
            ast
        ),
        ValueError,
        "exact local authored components"
    );
}

/// tests/test_semantic_window_named.py::test_equal_reconstructed_typed_occurrence_and_provenance_remain_valid
#[test]
fn test_equal_reconstructed_typed_occurrence_and_provenance_remain_valid() {
    let mut s = adversarial_state();
    let direct = s.direct.clone();
    let reconstructed_occurrence =
        replace!(*direct.occurrence, kind = direct.occurrence.kind).unwrap();
    let reconstructed_base =
        replace!(*direct.base, owner = used(&reconstructed_occurrence); &s.ast).unwrap();
    let ordering = direct
        .ordering_provenance
        .clone()
        .expect("an ordering provenance");
    let reconstructed_provenance = replace!(*ordering, component = ordering.component).unwrap();
    let reconstructed = replace!(
        *direct,
        occurrence = reconstructed_occurrence,
        base = reconstructed_base,
        ordering_provenance = Some(reconstructed_provenance);
        &s.ast
    )
    .unwrap();
    assert_eq!(reconstructed.occurrence, direct.occurrence);
    assert!(!Arc::ptr_eq(&reconstructed.occurrence, &direct.occurrence));
    let resolved = resolve_use(
        &mut s.ast,
        &reconstructed,
        WindowFrameApplicability::Applicable,
    );
    let ordering = &resolved.ordering_provenance;
    let reconstructed_resolved_provenance =
        replace!(**ordering, component = ordering.component).unwrap();
    assert_eq!(
        replace!(*resolved, ordering_provenance = reconstructed_resolved_provenance; &s.ast)
            .unwrap()
            .ordering_provenance,
        resolved.ordering_provenance
    );
}

/// tests/test_semantic_window_named.py::test_invariant_matrix_declares_every_live_layer_slot_and_origin
#[test]
fn test_invariant_matrix_declares_every_live_layer_slot_and_origin() {
    assert_eq!(EXPECTED_PROVENANCE_ORIGIN_MATRIX.len(), 9);
    let declared: std::collections::HashSet<(Layer, K)> = (EXPECTED_PROVENANCE_ORIGIN_MATRIX
        .iter())
    .map(|(layer, component, _)| (*layer, *component))
    .collect();
    let every: std::collections::HashSet<(Layer, K)> =
        [Layer::Template, Layer::ComposedUse, Layer::ResolvedUse]
            .into_iter()
            .flat_map(|layer| K::ALL.iter().map(move |component| (layer, *component)))
            .collect();
    assert_eq!(declared, every);
    let ordered: Vec<(K, K)> = K::ALL
        .iter()
        .flat_map(|slot| {
            K::ALL
                .iter()
                .filter(move |kind| *kind != slot)
                .map(move |kind| (*slot, *kind))
        })
        .collect();
    assert_eq!(CROSS_SLOT_KIND_MATRIX.to_vec(), ordered);
    for (layer, component, origins) in EXPECTED_PROVENANCE_ORIGIN_MATRIX {
        assert_eq!(
            origins.contains(&O::NotApplicable),
            component == K::Frame && layer == Layer::ResolvedUse
        );
        assert_eq!(
            origins.contains(&O::EffectiveDefault),
            layer == Layer::ResolvedUse
        );
    }
}

/// tests/test_semantic_window_named.py::test_cross_slot_matrix_rejects_every_representable_origin
#[test]
fn test_cross_slot_matrix_rejects_every_representable_origin() {
    let CarrierMatrix { ast, rows, .. } = provenance_carrier_matrix();
    let expected: std::collections::HashSet<(Layer, K, O)> = (EXPECTED_PROVENANCE_ORIGIN_MATRIX
        .iter())
    .flat_map(|(layer, component, origins)| {
        origins
            .iter()
            .map(move |origin| (*layer, *component, *origin))
    })
    .collect();
    let keys: std::collections::HashSet<(Layer, K, O)> = rows.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys.len(), rows.len());
    assert_eq!(keys, expected);
    assert_eq!(expected.len(), 22);
    let mut attempts = 0;
    for ((_, slot, origin), carrier) in &rows {
        let provenance = carrier.slot(*slot);
        assert_eq!((provenance.component, provenance.origin), (*slot, *origin));
        for (expected_slot, wrong_kind) in CROSS_SLOT_KIND_MATRIX {
            if expected_slot != *slot {
                continue;
            }
            attempts += 1;
            let forged = replace!(*provenance, component = wrong_kind)
                .and_then(|forged| carrier.with_slot(&ast, *slot, forged));
            assert_py_err!(forged, ValueError);
        }
    }
    assert_eq!(attempts, 44);
}
