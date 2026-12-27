//! `tests/test_sql_aggregate_ordered_value.py` (base `c32efdd`): a native MySQL first/last
//! description forged by record, refused by its compiled template. The fixture is
//! `_ranked(directory, "mysql", body)`'s inputs (`dump_wire.py`'s `ranked/tampered`). The
//! observation half reads `_pietto_sql_emission_pure_boundary`, a Python test-side reader with
//! no product counterpart: not ported. The WHERE law's port compiles the test's own body over the
//! same fixture's header and contract.
use pietto_exec::_project::project_execution_template::prepare_compiled_template;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, SchemaError, Value as W,
};

use pietto_emit::_project::project_sql_emission_aggregation as grouping;
use pietto_execution::execution::_query::CompileQueryError;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as X, ProjectSQLIsNull,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use std::sync::Arc;

use crate::forge_l5fp_exec2::test_execution_compiled_bundle as bundle;
use pietto_ast::ast_nodes::Ast;
use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::forge_hooks::{Patch, original, patch};
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission_ast::Available;
use pietto_emit::_project::project_sql_emission_rows::{Realization, ReferenceNode, int_of};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef as Ref;
use pietto_plan::_project::project_sql_plan_aggregation::{
    ProjectSQLAggregate, ProjectSQLGroupKey,
};
use pietto_semantic::semantic::model::ValueType;

use crate::forge_l5fp_exec2::test_execution_compiled_bundle::{
    built, compiled, field, loaded, pair, supported, untouched, with_field,
};

/// `_query(select, where=where, grouped=grouped, header=header)`: one `result` over `rows`.
fn query_of(select: &str, r#where: &str, grouped: bool, header: &str) -> String {
    let mut body = format!("query result{header}:\n    from rows\n");
    if !r#where.is_empty() {
        body += &format!("    where {where}\n");
    }
    body += if grouped {
        "    group by shop\n    select:\n        shop\n"
    } else {
        "    select:\n"
    };
    for item in select.split("; ") {
        body += &format!("        {item}\n");
    }
    if grouped {
        body += "    order by shop\n";
    }
    body
}

/// `_query(select, where=where)`: one grouped `result` over `rows`.
fn query(select: &str, r#where: &str) -> String {
    query_of(select, r#where, true, "")
}

/// `document[key]` of a JSON object.
fn get<'a>(document: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = document else {
        panic!("an object")
    };
    let found = (pairs.iter()).find(|(k, _)| *k == Key::Str(PyStr::from(key)));
    &found.unwrap_or_else(|| panic!("{key}")).1
}

fn string(value: &Json) -> String {
    let Json::Str(text) = value else {
        panic!("a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// `_public(_ranked(directory, "mysql", body))`: the refused compile's public document.
fn refusal(body: &str) -> Json {
    let Err(CompileQueryError::CompileRejected(refused)) = ranked(body) else {
        panic!("compiled: {body}")
    };
    pyvalue::json_read::loads_bytes(&refused.emission, &mut Default::default())
        .expect("the emission is JSON")
}

/// `[(b.code, b.detail) for b in outcome.blockers]` (or the diagnostics' codes) of `document`.
fn issues(document: &Json, key: &str) -> Vec<(String, String)> {
    let Json::Array(items) = get(document, key) else {
        panic!("{key}")
    };
    (items.iter())
        .map(|item| {
            let detail = match key {
                "blockers" => string(get(get(item, "subject"), "detail")),
                _ => String::new(),
            };
            (string(get(item, "code")), detail)
        })
        .collect()
}

/// `main` with its query replaced by `body` (the dumped case's header kept).
fn with_body(main: &str, body: &str) -> String {
    let at = main.find("query result:").expect("the header");
    format!("{}{body}", &main[..at])
}

/// `_ranked(directory, "mysql", body).artifact`: the live emission's project artifact.
fn emitted(body: &str) -> Option<Arc<dyn EmissionArtifact>> {
    bundle::emitted("ranked/tampered", |main| with_body(main, body))
}

/// `_ranked(directory, "mysql", body)`: `body` under the dumped case's header and contract.
fn ranked(
    body: &str,
) -> Result<Arc<pietto_execution::execution::_query::CompiledQuery>, CompileQueryError> {
    compiled("ranked/tampered", |main| with_body(main, body))
}

/// A copy of `plan` with `expressions` (the plan has no `Clone`).
macro_rules! with_expressions {
    ($plan:expr, $expressions:expr; $($field:ident),* $(,)?) => {
        ProjectSQLPlan {
            literal_policy: $plan.literal_policy,
            expressions: $expressions,
            $($field: $plan.$field.clone(),)*
        }
    };
}

/// tests/test_sql_aggregate_ordered_value.py::test_the_ranked_where_law_reads_only_is_not_none
#[test]
fn test_the_ranked_where_law_reads_only_is_not_none() {
    let body = query("f = first(v_int, order by a, id)", "a is not None");
    let refused = refusal(&body.replace("not ", ""));
    let codes: Vec<_> = (issues(&refused, "blockers").into_iter())
        .map(|(code, _)| code)
        .collect();
    assert_eq!(codes, ["PIE-B1003"]);

    let artifact = emitted(&body).expect("`is not None` emits");
    let base = artifact.base().expect("a project artifact");
    let Plan::ProjectSQLPlan(plan) = &base.request.verification.plan else {
        panic!("a plan")
    };
    // `replace(node, expression=replace(node.expression, negated=False))` of each `is null` node:
    // the AST node copied into a copy of the arena, the plan node pointing at it.
    let mut arena = (*base.arena).clone();
    let expressions = (plan.expressions.iter())
        .map(|node| match node {
            X::ProjectSQLIsNull(test) => {
                let mut flipped = base.arena.get(test.expression).clone();
                flipped.negated = false;
                X::ProjectSQLIsNull(Arc::new(ProjectSQLIsNull {
                    r#ref: test.r#ref.clone(),
                    site: test.site.clone(),
                    value_type: test.value_type.clone(),
                    expression: arena.push(flipped),
                    value: test.value.clone(),
                }))
            }
            other => other.clone(),
        })
        .collect();
    let flipped = with_expressions!(plan, expressions;
        parameters, literal_sites, literal_slots, bind_uses, fixed_envelope, scope, bindings,
        sources, blocks, input_uses, source_ports, input_ports, all_exports, exports, projections,
        boundaries, expression_block_uses, captures, symbols, origins, demands, expression_sites,
        operands, stage_ports, let_values, filters, joins, join_inputs, join_ports,
        relationship_matches, join_tails, single_matches, single_match_proofs, aggregations,
        group_keys, aggregates, aggregate_projections, aggregate_risks, windows, window_uses,
        window_arguments, window_policies, window_projections, result_boundaries, result_ports,
        distincts, quotient_fields, orders, order_items, order_expressions, order_uses,
        hidden_order_requirements, result_limits, result_exports, set_bodies, set_operands,
        set_inputs, set_columns, values_bodies, values_columns, collects, unnests);
    for (ast, law, admitted) in [(&*base.arena, &**plan, true), (&arena, &flipped, false)] {
        let found = grouping::_ranked_filter(ast, law, &grouping::_ranked_origin(law));
        assert_eq!(found.is_some(), admitted);
    }
}

/// MySQL computes each OVER clause apart that repeats a window's text: the values of one order read
/// one rank.
#[test]
fn test_first_and_last_values_of_one_order_read_one_rank() {
    let select = "f = first(v_int, order by a, id); l = last(v_int, order by a, id); \
                  t = first(v_text, order by a, id); m = last(v_text, order by a, id)";
    let artifact = emitted(&query(select, "a is not None")).expect("first and last emit");
    let rendered = &artifact.base().expect("a project artifact").rendered;
    let sql = String::from_utf8_lossy(&rendered.sql);
    assert_eq!(sql.matches("ROW_NUMBER() OVER (").count(), 2, "{sql}");
    let ranks: Vec<_> = (sql.split("MAX(CASE WHEN `t1`.`").skip(1))
        .map(|read| &read[..2])
        .collect();
    assert_eq!(ranks, ["r1", "r2", "r1", "r2"], "{sql}");
}

/// The emission laws Python's `FORGERIES` replace (`monkeypatch.setattr(grouping, law, ...)`).
#[derive(Clone, Copy)]
enum Law {
    /// `ranked_value`, also admitting a `Bool` carrier.
    BoolValue,
    /// `ranked_value`, also admitting a `Decimal` carrier.
    DecimalValue,
    /// `_binary_varchar`, also admitting `VARCHAR(255)`.
    Varchar255,
    /// `ranked_inputs`, `_admit`.
    Inputs,
    /// `ranked_statement`, `_admit`.
    Statement,
    /// `_ranked_filter`, `_no_test`.
    Filter,
    /// `_non_null_int`, `_admit`.
    NonNullInt,
}

fn value_or(r: Option<&Realization>, tag: &str) -> bool {
    original("grouping.ranked_value", || grouping::ranked_value(r))
        || r.is_some_and(|r| r.tag == tag)
}

fn bool_value(r: Option<&Realization>) -> bool {
    value_or(r, "Bool")
}

fn decimal_value(r: Option<&Realization>) -> bool {
    value_or(r, "Decimal")
}

fn varchar_255(r: &Realization) -> bool {
    original("grouping._binary_varchar", || grouping::_binary_varchar(r))
        || r.storage.get("length").and_then(int_of) == Some(255)
}

fn admit_inputs(
    _: &Ast,
    _: &ProjectSQLPlan,
    _: &Available,
    _: &[Arc<ProjectSQLGroupKey>],
    _: &[Arc<ProjectSQLAggregate>],
    _: ReferenceNode,
) -> bool {
    true
}

fn admit_statement(_: &Ast, _: &ProjectSQLPlan) -> bool {
    true
}

fn admit_int(_: &ValueType) -> bool {
    true
}

/// `_ranked_filter`'s answer: (the `is not None` fields, the `== p` fields).
type Filtered = (Vec<Option<Arc<Ref>>>, Vec<Option<Arc<Ref>>>);

/// A WHERE outside the class read as one that tests and compares nothing.
fn no_test(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    origin: &dyn Fn(&Arc<Ref>) -> Option<Arc<Ref>>,
) -> Option<Filtered> {
    original("grouping._ranked_filter", || {
        grouping::_ranked_filter(ast, plan, &origin)
    })
    .or(Some((Vec::new(), Vec::new())))
}

fn install(law: Law) -> Patch {
    type Value = fn(Option<&Realization>) -> bool;
    match law {
        Law::BoolValue => patch("grouping.ranked_value", bool_value as Value),
        Law::DecimalValue => patch("grouping.ranked_value", decimal_value as Value),
        Law::Varchar255 => patch(
            "grouping._binary_varchar",
            varchar_255 as fn(&Realization) -> bool,
        ),
        Law::Inputs => patch(
            "grouping.ranked_inputs",
            admit_inputs as grouping::RankedInputs,
        ),
        Law::Statement => patch(
            "grouping.ranked_statement",
            admit_statement as fn(&Ast, &ProjectSQLPlan) -> bool,
        ),
        Law::Filter => patch(
            "grouping._ranked_filter",
            no_test as grouping::RankedFilterLaw,
        ),
        Law::NonNullInt => patch(
            "grouping._non_null_int",
            admit_int as fn(&ValueType) -> bool,
        ),
    }
}

/// tests/test_sql_aggregate_ordered_value.py::test_each_reader_refuses_first_or_last_forged_past_the_class
///
/// Emission under the forged law verifies and exports; once the law is back, the verifier finds
/// `plan_ast_correspondence`, the compiled template `COMPILED_AGGREGATE_ARGUMENT`, and the same
/// body compiles to one PIE-B1003 per first/last. The pure-boundary observation is a Python
/// test-side reader (not ported).
#[test]
fn test_each_reader_refuses_first_or_last_forged_past_the_class() {
    use Law::*;
    const FIRST: &str = "f = first(v_int, order by id)";
    let q = |select: &str, r#where: &str| query_of(select, r#where, true, "");
    let p = |r#where: &str, header: &str| query_of(FIRST, r#where, true, header);
    let ordered = "fi = first(v_int, order by a, id); lt = last(v_text, order by ";
    let forgeries: [(&str, &[Law], String); 22] = [
        (
            "bool_value",
            &[BoolValue],
            q("f = first(v_bool, order by id)", ""),
        ),
        (
            "decimal_9_2_value",
            &[DecimalValue],
            q("f = first(v_dec9, order by id)", ""),
        ),
        (
            "varchar_255_value",
            &[Varchar255],
            q("f = first(v_wide, order by id)", ""),
        ),
        (
            "text_group_key",
            &[Inputs],
            q(FIRST, "").replace("shop", "n_text"),
        ),
        (
            "descending_order",
            &[Statement],
            q(FIRST, "").replace("order by shop", "order by shop desc"),
        ),
        ("where_comparison", &[Filter], q(FIRST, "a > 1")),
        ("limit", &[Statement], q(FIRST, "") + "    limit 2\n"),
        (
            "where_value_test",
            &[Statement],
            q(FIRST, "v_int is not None"),
        ),
        (
            "where_test_twice",
            &[Statement],
            q(
                "f = first(v_int, order by a, id)",
                "a is not None and a is not None",
            ),
        ),
        (
            "where_non_null_test",
            &[Filter],
            q("f = first(v_int, order by n_int, id)", "n_int is not None"),
        ),
        (
            "nullable_parameter",
            &[NonNullInt],
            p("shop == g", "(g: Int | None)"),
        ),
        (
            "parameter_not_equal",
            &[Statement, Inputs],
            p("shop != g", "(g: Int)"),
        ),
        (
            "two_parameters",
            &[Statement],
            p("shop == g and shop == h", "(g: Int, h: Int)"),
        ),
        (
            "parameter_off_key",
            &[Statement],
            p("n_int == g", "(g: Int)"),
        ),
        ("unread_parameter", &[Statement], p("", "(g: Int)")),
        (
            "global_int_parameter",
            &[Inputs],
            query_of(FIRST, "n_small == g", false, "(g: Int)"),
        ),
        (
            "parameter_first",
            &[Statement, Inputs],
            p("g == shop", "(g: Int)"),
        ),
        (
            "field_compared_with_field",
            &[Statement, Inputs],
            p("shop == n_int", "(g: Int)"),
        ),
        (
            "where_call_test",
            &[Statement, Inputs],
            q(FIRST, "lower(t) is not None"),
        ),
        (
            "two_key_lists",
            &[Statement],
            q(
                "fi = first(v_int, order by id); lf = last(v_float, order by n_int, id)",
                "",
            ),
        ),
        (
            "key_list_direction",
            &[Statement],
            q(&format!("{ordered}a desc, id)"), "a is not None"),
        ),
        (
            "key_list_order",
            &[Statement],
            q(&format!("{ordered}id, a)"), "a is not None"),
        ),
    ];
    for (name, laws, body) in &forgeries {
        let (artifact, built) = {
            let _patches: Vec<Patch> = laws.iter().map(|law| install(*law)).collect();
            let artifact = emitted(body).unwrap_or_else(|| panic!("{name}: not VERIFIED"));
            let base = artifact.base().expect("a project artifact");
            let built = build_compiled(
                &base.arena,
                base,
                None,
                None,
                &ExecArtifactPortImpl,
                supported(),
                Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            )
            .unwrap_or_else(|_| panic!("{name}: build_compiled"));
            (artifact, built)
        };
        let base = artifact.base().expect("a project artifact");
        assert_eq!(
            verify_project_sql_emission(&artifact, &base.request).issues,
            ["plan_ast_correspondence"],
            "{name}"
        );
        let raised = prepare_compiled_template(&built, &supported())
            .err()
            .unwrap_or_else(|| panic!("{name}: the compiled template accepted"));
        assert_eq!(
            (raised.class, &*raised.message),
            ("CompiledError", "COMPILED_AGGREGATE_ARGUMENT"),
            "{name}"
        );
        let count = body.matches("first(").count() + body.matches("last(").count();
        let blocker = ("PIE-B1003".to_owned(), "first_last_not_admitted".to_owned());
        assert_eq!(
            issues(&refusal(body), "blockers"),
            vec![blocker; count],
            "{name}"
        );
    }
}

/// tests/test_sql_aggregate_ordered_value.py::test_a_tampered_ranked_bundle_or_observation_is_refused
#[test]
fn test_a_tampered_ranked_bundle_or_observation_is_refused() {
    let built = built("ranked/tampered");
    untouched(&built);
    let description = &built.description;
    let sources: Vec<_> = (description.records())
        .filter(|r| r.address.kind == "source")
        .collect();
    let [source] = &sources[..] else {
        panic!("one source")
    };
    let declaration = field(source, "declaration").clone();
    type Forge = Box<dyn Fn(&[Arc<Record>]) -> Vec<Arc<Record>>>;
    fn each_record(edit: impl Fn(&Record) -> Record + 'static) -> Forge {
        Box::new(move |records| records.iter().map(|r| Arc::new(edit(r))).collect())
    }
    let forges: Vec<Forge> = vec![
        // The result ordered descending.
        each_record(|r| {
            if r.address.kind != "result" {
                return r.clone();
            }
            let W::Tuple(ordering) = field(r, "ordering") else {
                panic!("ordering")
            };
            let ordering = (ordering.iter())
                .map(|item| {
                    let W::Tuple(pair) = item else {
                        panic!("a key")
                    };
                    W::Tuple(vec![
                        pair[0].clone(),
                        W::Str("desc".into()),
                        pair[2].clone(),
                    ])
                })
                .collect();
            with_field(r, "ordering", W::Tuple(ordering))
        }),
        // The WHERE an `or`.
        each_record(|r| {
            if r.address.kind == "operation" && *field(r, "operator") == pair("binary", "and") {
                with_field(r, "operator", pair("binary", "or"))
            } else {
                r.clone()
            }
        }),
        // The aggregate too: a WHERE row alone fails the stage chain first.
        each_record(move |r| {
            if r.address.kind == "aggregate"
                || (r.address.kind == "row" && *field(r, "stage") == W::Str("where".into()))
            {
                with_field(r, "owner", declaration.clone())
            } else {
                r.clone()
            }
        }),
        // An operation no predicate reads.
        Box::new(|records| {
            let operations: Vec<_> = (records.iter())
                .filter(|r| r.address.kind == "operation")
                .collect();
            let mut records = records.to_vec();
            if !operations.is_empty() {
                records.push(Arc::new(Record {
                    address: Address {
                        kind: "operation".to_owned(),
                        position: i64::try_from(operations.len()).expect("a position"),
                    },
                    values: operations[1].values.clone(),
                }));
            }
            records
        }),
    ];
    for (index, forge) in forges.iter().enumerate() {
        let forged = Description {
            members: (description.members.iter())
                .map(|(member, records)| (member.clone(), forge(records)))
                .collect(),
            ..description.clone()
        };
        let refusal = match loaded(&forged) {
            Err(SchemaError::Compiled(error)) => error.0,
            Err(other) => panic!("not a CompiledError: {other:?}"),
            Ok(root) => match prepare_compiled_template(&root, &supported()) {
                Ok(_) => panic!("forge {index} loaded"),
                Err(raised) => {
                    assert_eq!(raised.class, "CompiledError", "{raised:?}");
                    raised.message
                }
            },
        };
        assert_eq!(refusal, "COMPILED_AGGREGATE_ARGUMENT", "forge {index}");
    }
}
