//! `tests/test_sql_join_emission.py` (base `c32efdd`): the hand-built JOIN relations of its
//! `_relation` / `_join` / `_read` builders, rendered by `render_join_sql` or
//! `render_relation_sql` as its `_sql` does.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    CallIR, ComparisonIR, ConnectorIR, ExpressionIR, FieldId, FieldRefIR, JoinEqualityIR,
    JoinHopIR, JoinIR, JoinKindIR, NullabilityIR, ProjectionIR, RelationIR, RelationInputIR,
    RelationInputRoleIR, RelationKindIR, RelationSourceIR, RowSchemaIR, SourceIR, SourceSpan,
    StaticValue, SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR,
};
use pietto_sql::sql::joins::{MYSQL, POSTGRESQL, render_conjunction_sql, render_join_sql};
use pietto_sql::sql::relations::{Sources, render_relation_sql};
use pietto_sql::sql::render::{SqlError, SqlErrorKind, SqlResultOf};

use JoinKindIR::{Anti, Cross, Full, Inner, Left, Right, Semi};

use super::{binary_at, callable, literal_at};

const DIALECTS: [&str; 2] = ["postgres", "mysql"];
const FULL_REFUSAL: &str = "PostgreSQL FULL JOIN {} needs an ON made only of equalities between \
Int fields of its two sides; Pietto does not rewrite other FULL JOIN conditions yet";
const PENDING_FULL_REFUSAL: &str =
    "A SEMI or ANTI JOIN before FULL JOIN {} is not available in PostgreSQL emission yet";

fn sp() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some("join-emission.pietto".into()),
        line: 3,
        column: 5,
        end_line: 3,
        end_column: 9,
    })
}

fn long_binding() -> String {
    "r".repeat(64)
}

/// `RELATIONS`: the relation each binding reads.
fn relation_of(binding: &str) -> &'static str {
    match binding {
        "orders" | "o" | "o2" | "_pietto_any_1" => "orders",
        "customers" | "customer" | "peer" => "customers",
        "region" => "regions",
        "c" => "named_customers",
        "lines" => "lines",
        "ship" => "shipments",
        other if other == long_binding() => "regions",
        other => panic!("no relation for {other}"),
    }
}

/// `NAMES`: the SQL name of each relation.
fn names_of(relation: &str) -> Vec<String> {
    match relation {
        "named_customers" => vec!["named_customers".into()],
        other => vec!["shop".into(), other.into()],
    }
}

/// `FULL_REFUSAL.format(binding)` and the like.
fn format(template: &str, binding: &str) -> String {
    template.replace("{}", binding)
}

/// `_for(dialect, postgresql)`.
fn for_(dialect: &str, postgresql: &str) -> String {
    if dialect == "postgres" {
        postgresql.to_owned()
    } else {
        postgresql.replace('"', "`").replace("PostgreSQL", "MySQL")
    }
}

fn symbol(namespace: SymbolNamespace, name: &str) -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace,
        name: name.into(),
    })
}

/// `_type(name)`: a non-null builtin.
fn ty(name: &str) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: Some(symbol(SymbolNamespace::Type, name)),
        canonical_symbol: Some(symbol(SymbolNamespace::Type, name)),
        declared_name: name.into(),
        canonical_name: name.into(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability: NullabilityIR::NonNull,
        digits: Default::default(),
    })
}

fn int() -> Arc<TypeRefIR> {
    ty("Int")
}
fn text() -> Arc<TypeRefIR> {
    ty("Text")
}
fn float() -> Arc<TypeRefIR> {
    ty("Float")
}
fn boolean() -> Arc<TypeRefIR> {
    ty("Bool")
}

/// `_read(bindings, "<binding>.<field>", value_type)`.
fn read_ref(bindings: &[&str], text: &str, value_type: Arc<TypeRefIR>) -> Arc<FieldRefIR> {
    let (binding, name) = text.split_once('.').expect("binding.field");
    Arc::new(FieldRefIR {
        span: sp(),
        value_type,
        name: name.into(),
        qualifier: vec![binding.into()],
        field: Some(Arc::new(FieldId {
            owner: Some(symbol(SymbolNamespace::Relation, relation_of(binding))),
            name: name.into(),
            input: Some(
                bindings
                    .iter()
                    .position(|b| *b == binding)
                    .expect("binding") as i64,
            ),
        })),
    })
}

fn read(bindings: &[&str], text: &str) -> ExpressionIR {
    ExpressionIR::FieldRefIR(read_ref(bindings, text, int()))
}

fn read_t(bindings: &[&str], text: &str, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::FieldRefIR(read_ref(bindings, text, value_type))
}

fn compare(left: ExpressionIR, operator: &str, right: ExpressionIR) -> ExpressionIR {
    ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
        span: sp(),
        value_type: boolean(),
        left,
        operator: operator.into(),
        right,
    }))
}

fn binary(left: ExpressionIR, operator: &str, right: ExpressionIR) -> ExpressionIR {
    binary_at(&sp(), &boolean(), left, operator, right)
}

fn literal(value: i128) -> ExpressionIR {
    literal_at(&sp(), &int(), StaticValue::Int(value))
}

/// A relationship equality, source field first, and both fields' type.
type Pair = (&'static str, &'static str, fn() -> Arc<TypeRefIR>);

fn pair(left: &'static str, right: &'static str) -> Pair {
    (left, right, int)
}

fn pair_t(left: &'static str, right: &'static str, value_type: fn() -> Arc<TypeRefIR>) -> Pair {
    (left, right, value_type)
}

/// `_join(kind, source, *pairs, on=on)`.
struct JoinSpec {
    kind: JoinKindIR,
    source: &'static str,
    pairs: Vec<Pair>,
    on: Option<ExpressionIR>,
}

fn join(kind: JoinKindIR, source: &'static str, pairs: Vec<Pair>) -> JoinSpec {
    JoinSpec {
        kind,
        source,
        pairs,
        on: None,
    }
}

fn join_on(kind: JoinKindIR, source: &'static str, pairs: Vec<Pair>, on: ExpressionIR) -> JoinSpec {
    JoinSpec {
        kind,
        source,
        pairs,
        on: Some(on),
    }
}

/// `_relation(bindings, *joins)`: input k has the binding `bindings[k]`.
fn relation(bindings: &[&str], joins: Vec<JoinSpec>) -> RelationIR {
    let index = |binding: &str| bindings.iter().position(|b| *b == binding).unwrap() as i64;
    let mut rows = vec![0];
    let mut built = Vec::new();
    for (position, spec) in joins.iter().enumerate() {
        let ordinal = position as i64 + 1;
        let source_input = index(spec.source);
        let equalities: Vec<_> = (spec.pairs.iter())
            .map(|(left, right, value_type)| {
                Arc::new(JoinEqualityIR {
                    left: read_ref(bindings, left, value_type()),
                    right: read_ref(bindings, right, value_type()),
                })
            })
            .collect();
        let hops = if equalities.is_empty() {
            vec![]
        } else {
            vec![Arc::new(JoinHopIR {
                relationship: "link".into(),
                left_input: source_input,
                right_input: ordinal,
                equalities,
                span: sp(),
            })]
        };
        let null_extends = match spec.kind {
            Left => vec![ordinal],
            Right => rows.clone(),
            Full => [rows.clone(), vec![ordinal]].concat(),
            _ => vec![],
        };
        built.push(Arc::new(JoinIR {
            ordinal,
            kind: spec.kind,
            source_input,
            source_inferred: false,
            target_input: ordinal,
            hops,
            condition: spec.on.clone(),
            null_extends,
            span: sp(),
            latest: None,
        }));
        if !matches!(spec.kind, Semi | Anti) {
            rows.push(ordinal);
        }
    }
    let inputs: Vec<_> = (bindings.iter().enumerate())
        .map(|(ordinal, binding)| {
            Arc::new(RelationInputIR {
                ordinal: ordinal as i64,
                role: if ordinal == 0 {
                    RelationInputRoleIR::From
                } else {
                    RelationInputRoleIR::Target
                },
                target: symbol(SymbolNamespace::Relation, relation_of(binding)),
                binding: (*binding).into(),
                visible: ordinal == 0 || !matches!(joins[ordinal - 1].kind, Semi | Anti),
                span: sp(),
            })
        })
        .collect();
    let relation = RelationIR {
        symbol: symbol(SymbolNamespace::Relation, "q"),
        name: "q".into(),
        kind: RelationKindIR::Query,
        source: Arc::new(RelationSourceIR {
            target: inputs[0].target.clone(),
            name: bindings[0].into(),
            span: sp(),
        }),
        filter: None,
        distinct: None,
        projections: vec![],
        row_schema: Arc::new(RowSchemaIR {
            fields: vec![],
            is_unknown: false,
        }),
        span: sp(),
        order_by: vec![],
        limit: None,
        group_keys: vec![],
        grouping_sets: vec![],
        result_predicate: None,
        qualify: None,
        named_windows: vec![],
        inputs,
        joins: built,
        set: None,
    };
    relation.__post_init__().expect("a valid relation");
    relation
}

/// `_sql(relation, dialect)`: the FROM and JOIN lines, then a WHERE of the pending filters.
fn sql(relation: &RelationIR, dialect: &str) -> SqlResultOf<String> {
    let postgres = dialect == "postgres";
    let quote = |parts: &[String]| {
        if postgres {
            pietto_sql::sql::render::quote_qualified_identifier(parts)
        } else {
            pietto_sql::sql::mysql_render::quote_qualified_identifier(parts)
        }
        .unwrap()
    };
    let inputs: Vec<String> = (relation.inputs.iter())
        .map(|item| {
            format!(
                "{} AS {}",
                quote(&names_of(&item.target.name)),
                quote(std::slice::from_ref(&item.binding))
            )
        })
        .collect();
    let target = if postgres { &POSTGRESQL } else { &MYSQL };
    let (mut lines, filters) = render_join_sql(relation, &inputs, target, None, false, false)?;
    if !filters.is_empty() {
        lines.push(format!("WHERE {}", render_conjunction_sql(&filters)));
    }
    Ok(lines.join("\n"))
}

/// `pytest.raises((ValueError, MySqlRenderError))`: the error and its `str()`.
fn refused(result: SqlResultOf<String>) -> SqlError {
    let error = result.expect_err("a refusal");
    assert!(
        matches!(
            error.kind,
            SqlErrorKind::ValueError | SqlErrorKind::MySqlRenderError
        ),
        "{error:?}"
    );
    error
}

const CORP: [&str; 4] = ["customers", "o", "region", "peer"];
const COR: [&str; 3] = ["customers", "o", "region"];
const OC: [&str; 2] = ["orders", "customer"];
const OCR: [&str; 3] = ["orders", "customer", "region"];
const LS: [&str; 2] = ["lines", "ship"];
const CUSTOMERS_FROM: &str = "FROM \"shop\".\"customers\" AS \"customers\"";
const REGION: &str = "\"shop\".\"regions\" AS \"region\"";
const PEER: &str = "\"shop\".\"customers\" AS \"peer\"";
const CUSTOMER_REGION_SQL: &str = "\"customers\".\"region_id\" = \"region\".\"id\"";
const PEER_IS_CUSTOMER_SQL: &str = "\"peer\".\"id\" = \"customers\".\"id\"";
const HAS_ORDERS: &str = "EXISTS (SELECT 1 FROM \"shop\".\"orders\" AS \"o\" \
WHERE \"customers\".\"id\" = \"o\".\"customer_id\")";
const HAS_NO_BIG_ORDERS: &str = "NOT EXISTS (SELECT 1 FROM \"shop\".\"orders\" AS \"o\" \
WHERE (\"customers\".\"id\" = \"o\".\"customer_id\") AND (\"o\".\"amount\" > 100))";
const NO_SECOND_ORDER: &str = "NOT EXISTS (SELECT 1 FROM \"shop\".\"orders\" AS \"o2\" \
WHERE \"customers\".\"id\" = \"o2\".\"customer_id\")";

fn customer_order() -> Pair {
    pair("customers.id", "o.customer_id")
}
fn customer_region() -> Pair {
    pair("customers.region_id", "region.id")
}
fn order_customer_pair() -> Pair {
    pair("orders.customer_id", "customer.id")
}
fn order_buyer() -> Pair {
    pair_t("orders.buyer", "customer.name", text)
}
fn big_order() -> ExpressionIR {
    compare(read(&CORP, "o.amount"), ">", literal(100))
}
fn peer_is_customer() -> ExpressionIR {
    compare(read(&CORP, "peer.id"), "==", read(&CORP, "customers.id"))
}
/// `_order_customer()`.
fn order_customer() -> ExpressionIR {
    compare(
        read(&OC, "orders.customer_id"),
        "==",
        read(&OC, "customer.id"),
    )
}
/// `_full_on(left, operator, right)`: a FULL JOIN of `customer` from `orders`.
fn full_on(left: &str, operator: &str, right: ExpressionIR) -> JoinSpec {
    join_on(
        Full,
        "orders",
        vec![],
        compare(read(&OC, left), operator, right),
    )
}

/// tests/test_sql_join_emission.py::test_pending_filters_enter_the_next_right_join_in_join_order
#[test]
fn test_pending_filters_enter_the_next_right_join_in_join_order() {
    let cases = || {
        vec![
            (
                "semi-left-right",
                relation(
                    &CORP,
                    vec![
                        join(Semi, "customers", vec![customer_order()]),
                        join(Left, "customers", vec![customer_region()]),
                        join_on(Right, "customers", vec![], peer_is_customer()),
                    ],
                ),
                format!(
                    "LEFT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n\
                     RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS})"
                ),
            ),
            (
                "semi-right-full",
                relation(
                    &CORP,
                    vec![
                        join(Semi, "customers", vec![customer_order()]),
                        join(Right, "customers", vec![customer_region()]),
                        join_on(Full, "customers", vec![], peer_is_customer()),
                    ],
                ),
                format!(
                    "RIGHT JOIN {REGION} ON ({CUSTOMER_REGION_SQL}) AND ({HAS_ORDERS})\n\
                     FULL JOIN {PEER} ON {PEER_IS_CUSTOMER_SQL}"
                ),
            ),
            (
                "anti-inner-right",
                relation(
                    &CORP,
                    vec![
                        join_on(Anti, "customers", vec![customer_order()], big_order()),
                        join(Inner, "customers", vec![customer_region()]),
                        join_on(Right, "customers", vec![], peer_is_customer()),
                    ],
                ),
                format!(
                    "INNER JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n\
                     RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_NO_BIG_ORDERS})"
                ),
            ),
            (
                "semi-anti-right",
                relation(
                    &["customers", "o", "o2", "peer"],
                    vec![
                        join(Semi, "customers", vec![customer_order()]),
                        join(
                            Anti,
                            "customers",
                            vec![pair("customers.id", "o2.customer_id")],
                        ),
                        join_on(Right, "customers", vec![], peer_is_customer()),
                    ],
                ),
                format!(
                    "RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS}) AND \
                     ({NO_SECOND_ORDER})"
                ),
            ),
            (
                "right-semi",
                relation(
                    &["customers", "region", "o"],
                    vec![
                        join(Right, "customers", vec![customer_region()]),
                        join(Semi, "customers", vec![customer_order()]),
                    ],
                ),
                format!("RIGHT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\nWHERE {HAS_ORDERS}"),
            ),
        ]
    };
    for dialect in DIALECTS {
        for (id, relation, expected) in cases() {
            if dialect == "mysql" && relation.joins.iter().any(|j| j.kind == Full) {
                let error = sql(&relation, dialect).expect_err(id);
                assert_eq!(error.kind, SqlErrorKind::MySqlRenderError, "{id}");
                assert_eq!(error.message, "MySQL has no FULL JOIN", "{id}");
                continue;
            }
            let mut expected = format!("{CUSTOMERS_FROM}\n{expected}");
            if dialect == "mysql" {
                // MySQL reads a semijoin or an antijoin in an outer JOIN's ON wrongly.
                let test = format!("({HAS_ORDERS})");
                expected = expected.replace(&test, &format!("({HAS_ORDERS} <> 0)"));
                for anti in [HAS_NO_BIG_ORDERS.to_owned(), NO_SECOND_ORDER.to_owned()] {
                    let exists = anti.strip_prefix("NOT ").expect("an antijoin");
                    expected = expected.replace(&anti, &format!("NOT ({exists} <> 0)"));
                }
            }
            assert_eq!(
                sql(&relation, dialect).expect(id),
                for_(dialect, &expected),
                "{id} {dialect}"
            );
        }
    }
}

/// tests/test_sql_join_emission.py::test_a_full_join_after_a_pending_filter_is_refused
#[test]
fn test_a_full_join_after_a_pending_filter_is_refused() {
    let cop = ["customers", "o", "peer"];
    let cases = || {
        vec![
            (
                relation(
                    &COR,
                    vec![
                        join(Semi, "customers", vec![customer_order()]),
                        join(Full, "customers", vec![customer_region()]),
                    ],
                ),
                "region",
            ),
            (
                relation(
                    &["customers", "o", "region", "o2", "peer"],
                    vec![
                        join(Semi, "customers", vec![customer_order()]),
                        join(Right, "customers", vec![customer_region()]),
                        join(
                            Semi,
                            "customers",
                            vec![pair("customers.id", "o2.customer_id")],
                        ),
                        join(Full, "customers", vec![pair("customers.id", "peer.id")]),
                    ],
                ),
                "peer",
            ),
            (
                relation(
                    &cop,
                    vec![
                        join(Anti, "customers", vec![customer_order()]),
                        join_on(
                            Full,
                            "customers",
                            vec![],
                            compare(
                                read_t(&cop, "peer.name", text()),
                                "==",
                                read_t(&cop, "customers.name", text()),
                            ),
                        ),
                    ],
                ),
                "peer",
            ),
        ]
    };
    for dialect in DIALECTS {
        for (relation, binding) in cases() {
            assert_eq!(
                refused(sql(&relation, dialect)).message,
                for_(dialect, &format(PENDING_FULL_REFUSAL, binding)),
                "{binding} {dialect}"
            );
        }
    }
}

/// tests/test_sql_join_emission.py::test_a_full_join_on_anything_else_is_refused
#[test]
fn test_a_full_join_on_anything_else_is_refused() {
    let cases = || {
        vec![
            (
                "text-key",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![],
                        compare(
                            read_t(&OC, "orders.buyer", text()),
                            "==",
                            read_t(&OC, "customer.name", text()),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "int-and-float",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![],
                        compare(
                            read(&OC, "orders.amount"),
                            "==",
                            read_t(&OC, "customer.score", float()),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "int-field-and-literal",
                relation(&OC, vec![full_on("orders.customer_id", "==", literal(1))]),
                "customer",
            ),
            (
                "two-target-fields",
                relation(
                    &OC,
                    vec![full_on(
                        "customer.id",
                        "==",
                        read(&OC, "customer.region_id"),
                    )],
                ),
                "customer",
            ),
            (
                "two-earlier-inputs",
                relation(
                    &OCR,
                    vec![
                        join(Inner, "orders", vec![order_customer_pair()]),
                        join_on(
                            Full,
                            "orders",
                            vec![],
                            compare(
                                read(&OCR, "orders.customer_id"),
                                "==",
                                read(&OCR, "customer.id"),
                            ),
                        ),
                    ],
                ),
                "region",
            ),
            (
                "not-an-equality",
                relation(
                    &OC,
                    vec![full_on("orders.customer_id", "<", read(&OC, "customer.id"))],
                ),
                "customer",
            ),
            (
                "not-equal",
                relation(
                    &OC,
                    vec![full_on(
                        "orders.customer_id",
                        "!=",
                        read(&OC, "customer.id"),
                    )],
                ),
                "customer",
            ),
            (
                "nested-and-bad-leaf",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![],
                        binary(
                            order_customer(),
                            "and",
                            binary(
                                order_customer(),
                                "and",
                                compare(read(&OC, "orders.id"), "!=", read(&OC, "customer.id")),
                            ),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "or",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![],
                        binary(
                            order_customer(),
                            "or",
                            compare(read(&OC, "orders.id"), "==", read(&OC, "customer.id")),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "computed-operand",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![],
                        compare(
                            binary_at(
                                &sp(),
                                &int(),
                                read(&OC, "orders.customer_id"),
                                "+",
                                literal(0),
                            ),
                            "==",
                            read(&OC, "customer.id"),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "int-hop-and-text-on",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![order_customer_pair()],
                        compare(
                            read_t(&OC, "customer.name", text()),
                            "==",
                            read_t(&OC, "orders.buyer", text()),
                        ),
                    )],
                ),
                "customer",
            ),
            (
                "text-hop",
                relation(&OC, vec![join(Full, "orders", vec![order_buyer()])]),
                "customer",
            ),
            (
                "float-hop",
                relation(
                    &OC,
                    vec![join(
                        Full,
                        "orders",
                        vec![pair_t("orders.score", "customer.score", float)],
                    )],
                ),
                "customer",
            ),
            (
                "composite-hop-with-a-text-pair",
                relation(
                    &LS,
                    vec![join(
                        Full,
                        "lines",
                        vec![
                            pair("lines.ord_id", "ship.ord_id"),
                            pair_t("lines.code", "ship.code", text),
                        ],
                    )],
                ),
                "ship",
            ),
            (
                "text-hop-and-int-on",
                relation(
                    &OC,
                    vec![join_on(
                        Full,
                        "orders",
                        vec![order_buyer()],
                        compare(
                            read(&OC, "customer.region_id"),
                            "==",
                            read(&OC, "orders.amount"),
                        ),
                    )],
                ),
                "customer",
            ),
        ]
    };
    for dialect in DIALECTS {
        for (id, relation, binding) in cases() {
            assert_eq!(
                refused(sql(&relation, dialect)).message,
                for_(dialect, &format(FULL_REFUSAL, binding)),
                "{id} {dialect}"
            );
        }
    }
}

/// `_mysql_source(name)` / `_postgres_source(name)`.
fn table_source(name: &str, connector: &str) -> Arc<SourceIR> {
    Arc::new(SourceIR {
        symbol: symbol(SymbolNamespace::Relation, name),
        name: name.into(),
        shape_symbol: None,
        row_schema: Arc::new(RowSchemaIR {
            fields: vec![],
            is_unknown: false,
        }),
        connector: Arc::new(ConnectorIR {
            name: connector.into(),
            arguments: vec![StaticValue::Str(format!("shop.{name}").into())],
            span: sp(),
        }),
        span: sp(),
    })
}

fn sources(items: &[Arc<SourceIR>]) -> Sources {
    (items.iter())
        .map(|item| (item.symbol.clone(), item.clone()))
        .collect()
}

/// `replace(relation, projections=(_projection("id", _read(bindings, "orders.id")),))`.
fn with_id_projection(relation: RelationIR, bindings: &[&str]) -> Arc<RelationIR> {
    let expression = read(bindings, "orders.id");
    Arc::new(RelationIR {
        projections: vec![Arc::new(ProjectionIR {
            name: Some("id".into()),
            type_ref: Some(int()),
            expression,
            span: sp(),
        })],
        ..relation
    })
}

/// tests/test_sql_join_emission.py::test_a_join_binding_postgresql_would_truncate_is_refused
#[test]
fn test_a_join_binding_postgresql_would_truncate_is_refused() {
    let long = long_binding();
    let bindings = ["orders", long.as_str()];
    let relation = with_id_projection(
        relation(&bindings, vec![join(Cross, "orders", vec![])]),
        &bindings,
    );
    let error = render_relation_sql(
        &relation,
        &sources(&[
            table_source("orders", "postgres.table"),
            table_source("regions", "postgres.table"),
        ]),
        &IndexMap::new(),
        true,
    )
    .unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::IdentifierTooLongError);
    assert_eq!(
        error.message,
        format!(
            "PostgreSQL identifier \"{}...\" is 64 bytes, over the 63 bytes PostgreSQL keeps \
             of a name",
            "r".repeat(24)
        )
    );
}

/// tests/test_sql_join_emission.py::test_every_join_input_resolves_before_a_binding_is_quoted
#[test]
fn test_every_join_input_resolves_before_a_binding_is_quoted() {
    let long = long_binding();
    let bindings = ["orders", long.as_str(), "customer"];
    let relation = with_id_projection(
        relation(
            &bindings,
            vec![join(Cross, "orders", vec![]), join(Cross, "orders", vec![])],
        ),
        &bindings,
    );
    let error = render_relation_sql(
        &relation,
        &sources(&[
            table_source("orders", "postgres.table"),
            table_source("regions", "postgres.table"),
            table_source("customers", "mysql.table"),
        ]),
        &IndexMap::new(),
        true,
    )
    .unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert_eq!(
        error.message,
        "PostgreSQL relation emission requires postgres.table(Text)"
    );
}

/// tests/test_sql_join_emission.py::test_a_join_kind_is_read_as_its_join_kind_or_refused
///
/// The `"outer"` case (`'outer' is not a valid JoinKindIR`) is type-enforced: `JoinIR.kind` is
/// the closed enum `JoinKindIR`; the `"full"` string is `JoinKindIR::Full`.
#[test]
fn test_a_join_kind_is_read_as_its_join_kind_or_refused() {
    let relation = relation(
        &OC,
        vec![join_on(
            Inner,
            "orders",
            vec![],
            compare(
                read_t(&OC, "orders.buyer", text()),
                "==",
                read_t(&OC, "customer.name", text()),
            ),
        )],
    );
    let forged = Arc::new(JoinIR {
        kind: Full,
        null_extends: vec![0, 1],
        ..(*relation.joins[0]).clone()
    });
    let relation = RelationIR {
        joins: vec![forged],
        ..relation
    };
    let error = sql(&relation, "postgres").unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert_eq!(error.message, format(FULL_REFUSAL, "customer"));
}

/// tests/test_sql_join_emission.py::test_join_and_exists_conditions_keep_the_text_null_guard
#[test]
fn test_join_and_exists_conditions_keep_the_text_null_guard() {
    let null = literal_at(&sp(), &boolean(), StaticValue::None);
    let condition = |callee_symbol: Option<Arc<SymbolId>>| {
        ExpressionIR::CallIR(Arc::new(CallIR {
            span: sp(),
            value_type: boolean(),
            callee: "coalesce".into(),
            callee_symbol,
            arguments: vec![null.clone(), null.clone()],
        }))
    };
    for kind in [Inner, Left, Right, Semi, Anti, Full] {
        let relation = relation(&OC, vec![join_on(kind, "orders", vec![], condition(None))]);
        let error = sql(&relation, "postgres").unwrap_err();
        assert_eq!(error.kind, SqlErrorKind::ValueError, "{kind:?}");
        let expected = if kind == Full {
            format(FULL_REFUSAL, "customer")
        } else {
            "PostgreSQL types a CASE, COALESCE or NULLIF of only NULL values as text, which a \
             condition does not take"
                .to_owned()
        };
        assert_eq!(error.message, expected, "{kind:?}");
        if kind != Full {
            let relation = relation_with(kind, condition(Some(callable("coalesce"))));
            let mysql = sql(&relation, "mysql").expect("MySQL SQL");
            assert!(mysql.contains("COALESCE(NULL, NULL)"), "{mysql}");
        }
    }
}

fn relation_with(kind: JoinKindIR, on: ExpressionIR) -> RelationIR {
    relation(&OC, vec![join_on(kind, "orders", vec![], on)])
}

/// The S25 sources of the test module, recorded by `stage2/prep/l5fp-emit1/s25_sources.py`
/// from its `_S25_*` constants and the 0.2.3 helper `asof_query`.
fn s25(key: &str) -> pyvalue::json::Value {
    let fixture = include_str!("../fixtures/forge_l5fp_emit1/s25.json");
    pietto_ir::oracle_codec::get(&pietto_ir::oracle_codec::parse(fixture), key).clone()
}

fn s25_text(value: &pyvalue::json::Value) -> String {
    let pyvalue::json::Value::Str(text) = value else {
        panic!("a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// tests/test_sql_join_emission.py::test_a_nul_cannot_spell_a_replaced_s25_name
#[test]
fn test_a_nul_cannot_spell_a_replaced_s25_name() {
    use pietto_sql::sql::mysql_paired::file_text;
    let source = s25_text(&s25("full_before"));
    let first = source.find("Order").unwrap();
    let at = first + 1 + source[first + 1..].find("Order").unwrap();
    let forged = format!(
        "{}\u{0}0.0\u{0}{}",
        &source[..at],
        &source[at + "Order".len()..]
    );
    assert!(file_text(&source).is_some());
    assert!(file_text(&forged).is_none());
}

/// tests/test_sql_join_emission.py::test_mysql_keeps_main_output_for_a_file_that_is_not_a_paired_form
///
/// Only the layout variants can pass both the source and emitted SQL checks.
#[test]
fn test_mysql_keeps_main_output_for_a_file_that_is_not_a_paired_form() {
    use pietto_sql::sql::mysql_paired::emit_paired;
    let main = s25_text(&s25("main"));
    let pyvalue::json::Value::Object(changes) = s25("unpaired") else {
        panic!("an object")
    };
    assert_eq!(changes.len(), 23);
    for (name, source) in &changes {
        let source = s25_text(source);
        let script_ir = super::compile_at(&source, "shop.pietto", true);
        let result = pietto_sql::sql::mysql::emit_mysql_sql(&script_ir, false).unwrap();
        let messages: Vec<_> = result.diagnostics.iter().map(|d| super::text(d)).collect();
        assert!(messages.contains(&main.as_str()), "{name:?}: {messages:?}");
        let pyvalue::json::Key::Str(label) = name else {
            panic!("fixture key")
        };
        let layout = matches!(
            label.as_str(),
            Some(
                "comment"
                    | "two_spaces"
                    | "blank_line_of_spaces"
                    | "trailing_space"
                    | "trailing_tab"
                    | "crlf"
                    | "bom"
            )
        );
        assert_eq!(
            emit_paired(&script_ir, Some(&source)).unwrap().is_some(),
            layout,
            "{name:?}"
        );
    }
}

/// tests/test_sql_join_emission.py::test_a_paired_s25_file_whose_emission_differs_keeps_main_output
///
/// L5-FORGE-INDEX Q2 (a): the Python test replaces `mysql_paired.FORMS` and
/// `mysql_paired.emit_mysql_sql`; here `emit_paired_over` takes both. The CLI keeps main's
/// result whenever `emit_paired` gives None (`cli.rs` `unwrap_or(result)`).
#[test]
fn test_a_paired_s25_file_whose_emission_differs_keeps_main_output() {
    use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
    use pietto_ir::ir::model::ScriptIR;
    use pietto_sql::sql::model::SqlResult;
    use pietto_sql::sql::mysql::emit_mysql_sql;
    use pietto_sql::sql::mysql_paired::{FORMS, emit_paired, emit_paired_over};

    let source = s25_text(&s25("full_before"));
    let script_ir = super::compile_at(&source, "shop.pietto", true);
    let main = emit_mysql_sql(&script_ir, false).unwrap();
    let messages: Vec<_> = main.diagnostics.iter().map(|d| super::text(d)).collect();
    assert_eq!(messages, [s25_text(&s25("main"))]);
    assert!(emit_paired(&script_ir, Some(&source)).unwrap().is_some());

    // Each form's SQL digest replaced by its file digest: another SQL keeps main's output.
    let forged: Vec<[&str; 2]> = FORMS.iter().map(|form| [form[0], form[0]]).collect();
    let forged: Vec<&[&str]> = forged.iter().map(|form| &form[..]).collect();
    let paired = emit_paired_over(&script_ir, Some(&source), &forged, emit_mysql_sql);
    assert_eq!(paired.unwrap(), None);

    // A refusal only the paired emission meets keeps main's output.
    fn refused(script_ir: &ScriptIR, asof_beside_full: bool) -> SqlResultOf<SqlResult> {
        let mut result = emit_mysql_sql(script_ir, asof_beside_full)?;
        result.diagnostics.push(Arc::new(Diagnostic {
            code: "PIE-B1000".into(),
            severity: Severity::Error,
            message: "later".into(),
            location: Arc::new(SourceLocation {
                path: Some("q.pietto".into()),
                line: 1,
                column: 1,
                end_line: None,
                end_column: None,
            }),
            suggestion: None,
            fixes: Vec::new(),
            related: Vec::new(),
        }));
        Ok(result)
    }
    let paired = emit_paired_over(&script_ir, Some(&source), FORMS, refused);
    assert_eq!(paired.unwrap(), None);
}
