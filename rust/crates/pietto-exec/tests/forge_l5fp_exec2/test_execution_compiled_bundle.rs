//! `tests/test_execution_compiled_bundle.py` (base `c32efdd`): compiled records forged inside a
//! built description, refused by `verify_description`, `verify_any_export` or `load_compiled`.

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_compiled::_project::project_compiled_build::CompiledBuild;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_verification::{
    verify_any_export, verify_description,
};
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, Records, SchemaError, VERSIONS, Value, content_pin, encode,
    fields_of,
};
use pietto_project_core::_project::project_join_conditions::ProjectJoinCondition;

use super::common::{build, join_contract, planned};
use crate::forge::{artifact, emission, supported};

const TARGETS: [&str; 2] = ["postgres", "mysql"];

/// `modern_predicate_bundle`: one compiled acquisition per target for call-boundary checks.
fn modern(
    target: &str,
) -> (
    CompiledBuild,
    pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) {
    let source = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n\
         source lhs: Row = {target}.table(\"lhs\")\nsource rhs: Row = {target}.table(\"rhs\")\n\
         relationship Active(l: Row, r: Row):\n    l.id == r.id and r.id > 0\n\
         relationship Either(l: Row, r: Row):\n    l.id == r.id or l.key == r.key\n\
         query result:\n    from lhs\n\
         \x20   inner join rhs on Active(lhs, rhs) and (Either(lhs, rhs) or not Active(lhs, rhs))\n\
         \x20   where Active(lhs, rhs)\n    select:\n        id = lhs.id\n\
         \x20       flag = Active(lhs, rhs)\n        coalesced = coalesce(rhs.key, lhs.id)\n\
         \x20       conditional = lhs.id if rhs.key is None else rhs.key\n\
         \x20       membership = lhs.id in (1, 2)\n        floating = Float(lhs.id)\n"
    );
    let (contract, policy) = join_contract(target);
    let outcome = emission(&source, &contract, policy);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
    let original = artifact(&outcome);
    (build(&original), original)
}

/// `_retained_any_bundle(directory, target, body)`: `result`, `unused_a` and `unused_b` with the
/// same body, each INNER JOIN of `bounded` requested.
fn retained_any(
    target: &str,
    body: &str,
) -> (
    CompiledBuild,
    pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
) {
    let header = format!(
        "shape Row:\n    id: Int\n    key: Int | None\n\
         source lhs: Row = {target}.table(\"lhs\")\nsource rhs: Row = {target}.table(\"rhs\")\n\
         relationship Same(left: Row, right: Row):\n    left.id == right.id\n\
         table ranked:\n    from rhs\n    where any(Same(local_row, local_row) for local_row in rhs)\n\
         \x20   select:\n        id = rhs.id\n        key = rhs.key\n    limit 1\n"
    );
    let source = header
        + &["result", "unused_a", "unused_b"]
            .map(|name| format!("query {name}:\n{body}"))
            .concat();
    let (contract, policy) = join_contract(target);
    fn bounded(ast: &Ast, condition: &ProjectJoinCondition) -> bool {
        ast.get(condition.r#use.clause).kind == AuthoredJoinKind::Inner
            && condition.r#use.target_binding.name == "bounded"
    }
    let outcome = planned(&source, &contract, policy, bounded);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
    let original = artifact(&outcome);
    (build(&original), original)
}

const ANY_BODY: &str = "    from lhs
    where any(Same(lhs, candidate) for candidate in rhs)
    let candidate = rhs
    inner join candidate on Same(lhs, candidate)
    let bounded = ranked
    inner join bounded on candidate.id == bounded.id
    where not any(Same(candidate, candidate) for candidate in rhs)
    select:
        id = lhs.id
        matched = candidate.id
";

/// MySQL refuses `ANY_VALUE_BODY`, which reads `ranked` three times: MySQL keeps a limited relation
/// in one temporary table for the statement and loses rows of a second read once it leaves memory.
const ANY_VALUE_TARGETS: [&str; 1] = ["postgres"];

const ANY_VALUE_BODY: &str = "    from lhs
    let candidate = rhs
    inner join candidate on Same(lhs, candidate) and any(Same(lhs, local_row) and local_row.id == candidate.id for local_row in rhs)
    let bounded = ranked
    inner join bounded on candidate.id == bounded.id
    let found = any(Same(candidate, local_row) for local_row in rhs)
    where lhs.key is None or any(Same(lhs, local_row) for local_row in rhs) or found
    select:
        id = lhs.id
        found
        again = not found
        nested = any(any(Same(parent_row, child_row) and child_row.id == lhs.id for child_row in rhs) for parent_row in rhs)
        nullable_flag = any(local_row.key == lhs.key for local_row in ranked)
        null_flag = any(None for local_row in ranked)
";

/// The description's records by address (`built.root.records`).
fn records(description: &Description) -> Records {
    (description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect()
}

fn field<'a>(record: &'a Record, name: &str) -> &'a Value {
    record.get(name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn at<'a>(records: &'a Records, value: &Value) -> &'a Record {
    let Value::Address(address) = value else {
        panic!("not an address: {value:?}")
    };
    &records[address]
}

fn items(value: &Value) -> &[Value] {
    let Value::Tuple(items) = value else {
        panic!("not a tuple: {value:?}")
    };
    items
}

fn text(value: &str) -> Value {
    Value::Str(value.to_owned())
}

fn of_kind<'a>(records: &'a Records, kind: &str) -> Vec<&'a Record> {
    records
        .values()
        .filter(|r| r.address.kind == kind)
        .collect()
}

/// `_set(record, field, value)`.
fn set(record: &Record, name: &str, value: Value) -> Record {
    let index = (fields_of(&record.address.kind)
        .expect("a record kind")
        .iter())
    .position(|f| *f == name)
    .expect("a field");
    let mut values = record.values.clone();
    values[index] = value;
    Record {
        address: record.address.clone(),
        values,
    }
}

/// `_forged(description, change)` where `change` keeps or drops (`None`) each record.
fn forged(description: &Description, change: impl Fn(&Record) -> Option<Record>) -> Description {
    Description {
        members: (description.members.iter())
            .map(|(name, members)| (name.clone(), members.iter().filter_map(&change).collect()))
            .collect(),
        ..description.clone()
    }
}

/// `forged` with `changed` in place of the record at its address.
fn replaced(description: &Description, changed: &Record) -> Description {
    forged(description, |r| {
        Some(if r.address == changed.address {
            changed.clone()
        } else {
            r.clone()
        })
    })
}

fn assert_category(result: Result<impl std::fmt::Debug, SchemaError>, category: &str) {
    match result {
        Err(SchemaError::Compiled(error)) => {
            assert_eq!(error.0, format!("COMPILED_{category}"));
        }
        other => panic!("not COMPILED_{category}: {other:?}"),
    }
}

/// tests/test_execution_compiled_bundle.py::test_compiled_modern_call_forgery_is_refused
#[test]
fn test_compiled_modern_call_forgery_is_refused() {
    for target in TARGETS {
        let (built, _) = modern(target);
        let description = &built.root.description;
        let records = records(description);
        let calls = of_kind(&records, "predicate_call");
        for mutation in [
            "drop_equality",
            "or_equality",
            "argument_ports",
            "argument_ordinal",
        ] {
            let arguments = items(field(calls[0], "arguments"));
            let changed = match mutation {
                "drop_equality" => (
                    set(calls[0], "equalities", Value::Tuple(vec![])),
                    "PREDICATE_EQUALITIES",
                ),
                "or_equality" => (
                    set(
                        calls[1],
                        "equalities",
                        field(calls[0], "equalities").clone(),
                    ),
                    "PREDICATE_EQUALITIES",
                ),
                "argument_ports" => (
                    set(
                        at(&records, &arguments[0]),
                        "ports",
                        field(at(&records, &arguments[1]), "ports").clone(),
                    ),
                    "PREDICATE_BINDING",
                ),
                _ => (
                    set(at(&records, &arguments[0]), "binding", Value::Int(1)),
                    "PREDICATE_BINDING",
                ),
            };
            assert_category(
                verify_description(&replaced(description, &changed.0), &ExecArtifactPortImpl),
                changed.1,
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_description_of_an_earlier_version_is_refused
#[test]
fn test_a_description_of_an_earlier_version_is_refused() {
    for target in TARGETS {
        let (built, _) = modern(target);
        let description = &built.root.description;
        let current: Vec<_> = VERSIONS.iter().map(|v| Value::Int(*v)).collect();
        assert_eq!(description.compatibility[..4], current[..]);
        let [schema, semantic, occurrence, profile] = VERSIONS;
        let earlier = [schema - 1, semantic, occurrence - 1, profile];
        for labels in [
            earlier,
            [VERSIONS[0], VERSIONS[1], earlier[2], earlier[3]],
            [earlier[0], earlier[1], VERSIONS[2], VERSIONS[3]],
        ] {
            let mut compatibility: Vec<_> = labels.iter().map(|v| Value::Int(*v)).collect();
            compatibility.push(description.compatibility[4].clone());
            let forged = Description {
                compatibility,
                ..Description::clone(description)
            };
            assert_category(
                verify_description(&forged, &ExecArtifactPortImpl),
                "COMPATIBILITY",
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_an_output_record_repeats_its_port_exactly
#[test]
fn test_an_output_record_repeats_its_port_exactly() {
    for target in TARGETS {
        let (built, _) = modern(target);
        let description = &built.root.description;
        let records = records(description);
        let first = &records[&Address::new("output", 0)];
        assert_eq!(
            field(first, "logical"),
            field(at(&records, field(first, "port")), "logical")
        );
        assert_eq!(field(first, "meaning"), &Value::None);
        for (name, value) in [
            (
                "logical",
                Value::Tuple(vec![text("collection"), text("non_null")]),
            ),
            (
                "logical",
                Value::Tuple(vec![text("Float"), text("nullable")]),
            ),
            ("meaning", text("UUID")),
        ] {
            let raw = encode(&replaced(description, &set(first, name, value)))
                .unwrap_or_else(|e| panic!("encode: {}", e.0));
            let pin = content_pin(&raw).unwrap_or_else(|e| panic!("pin: {}", e.0));
            assert_category(
                load_compiled(
                    &raw,
                    &pin,
                    &built.producer,
                    &built.compatibility,
                    &supported(),
                    std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
                    &ExecArtifactPortImpl,
                )
                .map(|_| ()),
                "OUTPUT_PORT",
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_compiled_any_mapping_forgery_is_refused
#[test]
fn test_compiled_any_mapping_forgery_is_refused() {
    for target in TARGETS {
        let (built, _) = retained_any(target, ANY_BODY);
        let description = &built.root.description;
        let records = records(description);
        let filters = of_kind(&records, "any_filter");
        let original = filters[0];
        for mutation in ["stage", "prefix", "context", "location", "sibling"] {
            let (name, replacement, category) = match mutation {
                "stage" => (
                    "join",
                    Value::Address(
                        (records.values())
                            .find(|r| {
                                r.address.kind == "join" && field(r, "kind") == &text("inner")
                            })
                            .expect("an inner join")
                            .address
                            .clone(),
                    ),
                    "ANY_STAGE",
                ),
                "context" => ("context", text("where"), "ANY_CONTEXT"),
                "location" => (
                    "location",
                    field(filters[filters.len() - 1], "location").clone(),
                    "ANY_LOCATION",
                ),
                "sibling" => ("join", field(filters[2], "join").clone(), "ANY_STAGE"),
                _ => ("prefix", Value::Int(1), "ANY_PREFIX"),
            };
            assert_category(
                verify_description(
                    &replaced(description, &set(original, name, replacement)),
                    &ExecArtifactPortImpl,
                ),
                category,
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_compiled_any_export_refuses_omitted_authored_inventory
#[test]
fn test_compiled_any_export_refuses_omitted_authored_inventory() {
    for target in TARGETS {
        let (built, original) = retained_any(target, ANY_BODY);
        let omitted: Records = (records(&built.root.description).into_iter())
            .filter(|(address, _)| address.kind != "any_filter")
            .collect();
        let pietto_exec::py::ArtifactFields::Project(base) = original.fields() else {
            panic!("a live artifact")
        };
        let pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) =
            &base.request.verification.plan
        else {
            panic!("a live plan")
        };
        assert_category(
            verify_any_export(&omitted, &base.arena, plan, None),
            "EXPORT_ANY_INVENTORY",
        );
    }
}

/// tests/test_execution_compiled_bundle.py::test_compiled_any_value_scope_forgery_is_refused
#[test]
fn test_compiled_any_value_scope_forgery_is_refused() {
    for target in ANY_VALUE_TARGETS {
        let (built, _) = retained_any(target, ANY_VALUE_BODY);
        let description = &built.root.description;
        let records = records(description);
        for mutation in ["sibling_input", "missing_values", "lost_predicate"] {
            let forged_description = match mutation {
                "sibling_input" => {
                    let original = (records.values())
                        .find(|r| r.address.kind == "read" && field(r, "role") == &text("any"))
                        .expect("an any read");
                    let r#use = at(&records, field(original, "use"));
                    let consumer_owner = field(at(&records, field(r#use, "consumer")), "owner");
                    let sibling = (records.values())
                        .find(|r| {
                            r.address.kind == "expression_block_use"
                                && field(r, "producer") == field(r#use, "producer")
                                && field(at(&records, field(r, "consumer")), "owner")
                                    != consumer_owner
                        })
                        .expect("a sibling use");
                    replaced(
                        description,
                        &set(original, "use", Value::Address(sibling.address.clone())),
                    )
                }
                "lost_predicate" => {
                    let original = (records.values())
                        .find(|r| {
                            r.address.kind == "operation"
                                && field(r, "operator")
                                    == &Value::Tuple(vec![text("exists"), text("exists")])
                                && !items(field(r, "operands")).is_empty()
                        })
                        .expect("an EXISTS operation");
                    replaced(
                        description,
                        &set(original, "operands", Value::Tuple(vec![])),
                    )
                }
                _ => forged(description, |r| {
                    (r.address.kind != "any_value").then(|| r.clone())
                }),
            };
            let category = match mutation {
                "sibling_input" => "ANY_SCOPE",
                "lost_predicate" => "ANY_READ_INVENTORY",
                _ => "ANY_VALUE_INVENTORY",
            };
            assert_category(
                verify_description(&forged_description, &ExecArtifactPortImpl),
                category,
            );
        }
    }
}

fn distinct(values: impl IntoIterator<Item = Value>) -> usize {
    let mut seen: Vec<Value> = Vec::new();
    for value in values {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen.len()
}

fn calls<'a>(records: &'a Records, owner: &Record) -> Vec<&'a Record> {
    pietto_project_base::_project::project_compiled_schema::predicate_calls(records, owner)
        .unwrap_or_else(|e| panic!("predicate_calls: {e:?}"))
}

fn label(records: &Records, declaration: &Value) -> String {
    match field(at(records, declaration), "label") {
        Value::Str(text) => text.clone(),
        other => panic!("not a label: {other:?}"),
    }
}

/// The loaded template of `built.root`: its compiled SQL and its plan's single-match counts.
fn loaded(built: &CompiledBuild) -> (Vec<u8>, usize, usize) {
    let template = pietto_exec::_project::project_execution_template::prepare_compiled_template(
        &built.root,
        &supported(),
    )
    .expect("compiled template");
    let pietto_exec::py::ArtifactFields::Compiled(a) = template.artifact.fields() else {
        panic!("a CompiledEmissionArtifact")
    };
    let plan = &a.request.verification.plan;
    (
        a.rendered.sql.clone(),
        plan.all_single_matches.len(),
        plan.single_matches.len(),
    )
}

/// tests/test_execution_compiled_bundle.py::test_compiled_any_retains_siblings_calls_and_hidden_binding_gaps
#[test]
fn test_compiled_any_retains_siblings_calls_and_hidden_binding_gaps() {
    for target in TARGETS {
        let (built, original) = retained_any(target, ANY_BODY);
        let description = &built.root.description;
        let records = records(description);
        let entry = &records[&description.query];
        assert_eq!(items(field(entry, "retained")).len(), 2);
        assert_eq!(items(field(entry, "requests")).len(), 3);
        let filters = of_kind(&records, "any_filter");
        let mut by_owner: Vec<(String, Vec<&Record>)> = Vec::new();
        for record in &filters {
            let join = at(&records, field(record, "join"));
            let owner = label(&records, field(join, "owner"));
            match by_owner.iter_mut().find(|(o, _)| *o == owner) {
                Some((_, list)) => list.push(record),
                None => by_owner.push((owner, vec![record])),
            }
        }
        let owners: Vec<_> = by_owner.iter().map(|(o, _)| o.as_str()).collect();
        assert_eq!(owners, ["result", "unused_a", "unused_b"]);
        for (_, owner_filters) in &by_owner {
            let [record] = owner_filters[..] else {
                panic!("one filter per owner")
            };
            assert_eq!(field(record, "prefix"), &Value::Int(0));
            assert_eq!(field(record, "context"), &text("join_filter"));
            let join = at(&records, field(record, "join"));
            assert_eq!(field(join, "kind"), &text("semi"));
            let [call] = calls(&records, join)[..] else {
                panic!("one call")
            };
            let arguments: Vec<_> = (items(field(call, "arguments")).iter())
                .map(|a| at(&records, a))
                .collect();
            assert_eq!(
                field(arguments[arguments.len() - 1], "binding"),
                &Value::Int(1)
            );
            assert_eq!(items(field(call, "equalities")).len(), 1);
            assert_eq!(field(join, "equalities"), &Value::Tuple(vec![]));
        }
        let values = of_kind(&records, "any_value");
        let ranked: Vec<_> = (records.values())
            .filter(|r| r.address.kind == "declaration" && field(r, "label") == &text("ranked"))
            .map(|r| Value::Address(r.address.clone()))
            .collect();
        let [ranked] = &ranked[..] else {
            panic!("one ranked declaration")
        };
        let consumer_owner = |value: &Record| {
            field(
                at(
                    &records,
                    field(at(&records, field(value, "read")), "consumer"),
                ),
                "owner",
            )
            .clone()
        };
        let shared: Vec<_> = values
            .iter()
            .filter(|r| &consumer_owner(r) == ranked)
            .collect();
        let [shared] = shared[..] else {
            panic!("one shared value")
        };
        assert_eq!(field(shared, "context"), &text("where"));
        assert_eq!(field(shared, "prefix"), &Value::Int(0));
        assert_eq!(values.len(), 4);
        let inner: Vec<_> = (records.values())
            .filter(|r| {
                r.address.kind == "join"
                    && field(r, "kind") == &text("inner")
                    && !calls(&records, r).is_empty()
            })
            .collect();
        assert_eq!(inner.len(), 3);
        for join in inner {
            let [call] = calls(&records, join)[..] else {
                panic!("one call")
            };
            let bindings: Vec<_> = (items(field(call, "arguments")).iter())
                .map(|a| field(at(&records, a), "binding").clone())
                .collect();
            assert_eq!(bindings, [Value::Int(0), Value::Int(2)]);
            let owner = label(&records, field(join, "owner"));
            let owner_filters = &by_owner
                .iter()
                .find(|(o, _)| *o == owner)
                .expect("filters")
                .1;
            let tails: Vec<_> = (values.iter())
                .filter(|r| &consumer_owner(r) == field(join, "owner"))
                .map(|r| at(&records, field(r, "read")))
                .collect();
            let [tail] = tails[..] else {
                panic!("one tail")
            };
            let [tail_call] = calls(&records, at(&records, field(tail, "consumer")))[..] else {
                panic!("one tail call")
            };
            let arguments: Vec<_> = (items(field(tail_call, "arguments")).iter())
                .map(|a| at(&records, a))
                .collect();
            let bindings: Vec<_> = arguments
                .iter()
                .map(|a| field(a, "binding").clone())
                .collect();
            assert_eq!(bindings, [Value::Int(0), Value::Int(0)]);
            let tail_address = Value::Address(tail.address.clone());
            assert_eq!(field(arguments[0], "use"), &tail_address);
            assert_eq!(field(arguments[1], "use"), &tail_address);
            assert_eq!(field(arguments[0], "ports"), field(arguments[1], "ports"));
            assert_eq!(field(tail_call, "equalities"), &Value::Tuple(vec![]));
            let mut right_uses: Vec<&Record> =
                [at(&records, field(owner_filters[0], "join")), join]
                    .iter()
                    .map(|stage| at(&records, &items(field(stage, "inputs"))[1]))
                    .collect();
            right_uses.push(tail);
            assert_eq!(
                distinct(right_uses.iter().map(|u| Value::Address(u.address.clone()))),
                3
            );
            assert_eq!(
                distinct(right_uses.iter().map(|u| field(u, "producer").clone())),
                1
            );
        }
        assert_eq!(
            distinct(filters.iter().map(|r| field(r, "location").clone())),
            3
        );
        assert_eq!(
            distinct(
                (values.iter())
                    .filter(|r| r.address != shared.address)
                    .map(|r| field(r, "location").clone())
            ),
            3
        );
        let (sql, all, selected) = loaded(&built);
        assert_eq!(sql, original.fields().rendered().sql);
        assert_eq!((all, selected), (3, 1));
    }
}

/// tests/test_execution_compiled_bundle.py::test_compiled_any_values_preserve_selected_and_retained_lexical_occurrences
#[test]
fn test_compiled_any_values_preserve_selected_and_retained_lexical_occurrences() {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
    for target in ANY_VALUE_TARGETS {
        let (built, original) = retained_any(target, ANY_VALUE_BODY);
        let records = records(&built.root.description);
        let mut per_owner: Vec<(String, Vec<&Record>)> = Vec::new();
        for value in of_kind(&records, "any_value") {
            let read = at(&records, field(value, "read"));
            let consumer = at(&records, field(read, "consumer"));
            let owner = label(&records, field(consumer, "owner"));
            match per_owner.iter_mut().find(|(o, _)| *o == owner) {
                Some((_, list)) => list.push(value),
                None => per_owner.push((owner, vec![value])),
            }
            let operation = at(&records, field(read, "operation"));
            assert_eq!(
                field(operation, "operator"),
                &Value::Tuple(vec![text("exists"), text("exists")])
            );
            assert_eq!(items(field(operation, "operands")).len(), 1);
            assert_eq!(
                field(operation, "logical"),
                &Value::Tuple(vec![text("Bool"), text("non_null")])
            );
        }
        let owners: Vec<_> = per_owner.iter().map(|(o, _)| o.as_str()).collect();
        assert_eq!(owners, ["ranked", "result", "unused_a", "unused_b"]);
        let (_, ranked) = per_owner.remove(0);
        let [shared] = ranked[..] else {
            panic!("one shared value")
        };
        assert_eq!(field(shared, "context"), &text("where"));
        assert_eq!(field(shared, "prefix"), &Value::Int(0));
        let pietto_exec::py::ArtifactFields::Project(base) = original.fields() else {
            panic!("a live artifact")
        };
        let pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) =
            &base.request.verification.plan
        else {
            panic!("a live plan")
        };
        let selected = (plan.expressions.iter())
            .filter(|e| matches!(e, ProjectSQLExpression::ProjectSQLAny(_)))
            .count();
        assert_eq!(per_owner[0].1.len() + 1, selected);
        for (_, values) in &per_owner {
            let contexts: Vec<_> = values.iter().map(|v| field(v, "context").clone()).collect();
            let mut expected: Vec<_> = ["on", "let", "where", "select", "any"].map(text).to_vec();
            let mut found = contexts.clone();
            found.sort_by_key(|v| format!("{v:?}"));
            found.dedup();
            expected.sort_by_key(|v| format!("{v:?}"));
            assert_eq!(found, expected);
            assert_eq!(
                distinct(values.iter().map(|v| field(v, "read").clone())),
                values.len()
            );
            assert_eq!(
                distinct(values.iter().map(|v| field(v, "location").clone())),
                values.len()
            );
            for value in values {
                let prefix = if field(value, "context") == &text("on") {
                    1
                } else {
                    2
                };
                assert_eq!(field(value, "prefix"), &Value::Int(prefix));
            }
        }
        for join in of_kind(&records, "join") {
            let found = calls(&records, join);
            let equalities =
                pietto_project_base::_project::project_compiled_schema::predicate_equalities(
                    &records, join,
                )
                .expect("equalities")
                .len();
            if found.is_empty() {
                // `candidate.id == bounded.id`, written by hand.
                assert_eq!(equalities, 1);
                continue;
            }
            let lengths: Vec<_> = found
                .iter()
                .map(|c| items(field(c, "equalities")).len())
                .collect();
            assert_eq!(lengths, [1, 0]);
            assert_eq!(equalities, 1);
        }
        let (sql, all, selected) = loaded(&built);
        assert_eq!(sql, original.fields().rendered().sql);
        assert_eq!((all, selected), (3, 1));
    }
}

/// `_relabelled(payload, marker)`: the same canonical payload under another format marker.
fn relabelled(payload: &[u8], marker: &str) -> Vec<u8> {
    use pyvalue::PyStr;
    use pyvalue::json::{DumpsOptions, Key, Value as Json};
    let text = std::str::from_utf8(payload).expect("UTF-8");
    let mut document =
        pyvalue::json_read::loads(&PyStr::from(text), &mut Default::default()).expect("JSON");
    let Json::Object(pairs) = &mut document else {
        panic!("an object")
    };
    let format = (pairs.iter_mut())
        .find(|(k, _)| *k == Key::Str(PyStr::from("format")))
        .expect("format");
    format.1 = Json::Str(PyStr::from(marker));
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: false,
        allow_nan: true,
        compact: true,
    };
    let dumped = pyvalue::json::dumps(&document, &options).expect("dumps");
    dumped.as_str().expect("UTF-8").as_bytes().to_vec()
}

fn format_of(payload: &[u8]) -> String {
    let text = std::str::from_utf8(payload).expect("UTF-8");
    let start = text.find(r#""format":""#).expect("format") + 10;
    text[start..start + text[start..].find('"').expect("end")].to_owned()
}

fn compiled_error<T>(
    result: Result<T, pietto_project_base::_project::project_compiled_schema::CompiledError>,
) -> String {
    match result {
        Ok(_) => panic!("no CompiledError"),
        Err(error) => error.0,
    }
}

/// `prepare_compiled_template(load_compiled(raw, expected_pin=, accepted_producer=,
/// accepted_compatibility=))`'s refusal as Python's `str(CompiledError)` (any other class is a
/// failure).
fn loaded_refusal(raw: &[u8], pin: &str, producer: &str, compatibility: &[Value]) -> String {
    let root = load_compiled(
        raw,
        pin,
        producer,
        compatibility,
        &supported(),
        std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        &ExecArtifactPortImpl,
    );
    let root = match root {
        Ok(root) => root,
        Err(SchemaError::Compiled(error)) => return error.0,
        Err(other) => panic!("not a CompiledError: {other:?}"),
    };
    match pietto_exec::_project::project_execution_template::prepare_compiled_template(
        &root,
        &supported(),
    ) {
        Ok(_) => panic!("loaded"),
        Err(raised) => {
            assert_eq!(raised.class, "CompiledError", "{raised:?}");
            raised.message
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_parameterized_root_travels_as_a_v2_payload
#[test]
fn test_a_parameterized_root_travels_as_a_v2_payload() {
    use pietto_project_base::_project::project_compiled_schema::{
        FORMAT, PARAMETERIZED_FORMAT, decode,
    };
    for target in TARGETS {
        let built = build(&artifact(&super::common::parameterized_outcome(
            target, "bind",
        )));
        assert_eq!(format_of(&built.payload), PARAMETERIZED_FORMAT);
        assert_ne!(PARAMETERIZED_FORMAT, FORMAT);
        let current: Vec<_> = VERSIONS.iter().map(|v| Value::Int(*v)).collect();
        assert_eq!(built.compatibility[..VERSIONS.len()], current[..]);
        // The unbound template decodes byte for byte and loads under its records.
        let decoded = decode(&built.payload).unwrap_or_else(|e| panic!("decode: {}", e.0));
        assert_eq!(
            encode(&decoded).unwrap_or_else(|e| panic!("{}", e.0)),
            built.payload
        );
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            &ExecArtifactPortImpl,
        )
        .expect("loaded");
        let loaded = pietto_exec::_project::project_execution_template::prepare_compiled_template(
            &root,
            &supported(),
        )
        .expect("template");
        let header: Vec<_> = (loaded.parameters.iter())
            .map(|p| (p.name.as_str(), p.tag.as_str(), p.nullable))
            .collect();
        assert_eq!(header, [("low", "Int", false), ("label", "Text", true)]);
        // The marker names the records: a v1 marker on it, a v2 marker on a root without
        // parameters and an unknown marker are all refused.
        let plain = build(&artifact(&crate::forge::fixture_outcome(&format!(
            "bag/{target}"
        ))));
        assert_eq!(format_of(&plain.payload), FORMAT);
        for (payload, marker, word) in [
            (&built.payload, FORMAT, "COMPILED_CANONICAL"),
            (&plain.payload, PARAMETERIZED_FORMAT, "COMPILED_CANONICAL"),
            (
                &built.payload,
                "pietto.compiled-execution.v3",
                "COMPILED_FORMAT",
            ),
        ] {
            assert_eq!(compiled_error(decode(&relabelled(payload, marker))), word);
        }
        let description = &built.root.description;
        let header: Vec<_> = description
            .records()
            .filter(|r| r.address.kind == "parameter")
            .cloned()
            .collect();
        let pairs: Vec<_> = header
            .iter()
            .map(|r| (field(r, "label").clone(), field(r, "tag").clone()))
            .collect();
        assert_eq!(
            pairs,
            [(text("low"), text("Int")), (text("label"), text("Text"))]
        );
        let reordered = replaced(description, &set(&header[1], "ordinal", Value::Int(0)));
        // One caller entry must never bind two parameters.
        let renamed = replaced(description, &set(&header[1], "label", text("low")));
        let unnamed = replaced(description, &set(&header[1], "label", text("a b;--")));
        for damaged in [reordered, renamed, unnamed] {
            assert_category(
                verify_description(&damaged, &ExecArtifactPortImpl),
                "PARAMETER",
            );
        }
        // Well-formed header records after the two the query declares.
        let declared = |count: i64| {
            let extra: Vec<_> = (header.len() as i64..count)
                .map(|i| Record {
                    address: Address::new("parameter", i),
                    values: set(
                        &set(&header[0], "ordinal", Value::Int(i)),
                        "label",
                        text(&format!("p{i}")),
                    )
                    .values,
                })
                .collect();
            Description {
                members: (description.members.iter())
                    .map(|(name, records)| {
                        let mut records = records.clone();
                        if name == "parameters" {
                            records.extend(extra.iter().cloned());
                        }
                        (name.clone(), records)
                    })
                    .collect(),
                ..Description::clone(description)
            }
        };
        verify_description(&declared(64), &ExecArtifactPortImpl).expect("64 parameters");
        assert_category(
            verify_description(&declared(65), &ExecArtifactPortImpl),
            "PARAMETER",
        );
        let retyped = replaced(description, &set(&header[0], "tag", text("Text")));
        let pin = content_pin(&encode(&retyped).unwrap_or_else(|e| panic!("{}", e.0)))
            .unwrap_or_else(|e| panic!("{}", e.0));
        let root = pietto_project_core::_project::model::CompiledProjectInput::new(
            std::sync::Arc::new(retyped.clone()),
            pin,
            retyped.producer.clone(),
            retyped.compatibility.clone(),
            std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        )
        .expect("a root");
        let refused = pietto_exec::_project::project_execution_template::prepare_compiled_template(
            &root,
            &supported(),
        );
        let Err(raised) = refused else {
            panic!("prepared")
        };
        assert_eq!(
            (raised.class, raised.message.as_str()),
            ("CompiledError", "COMPILED_OPERATOR_TYPE")
        );
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_repinned_v2_payload_with_valid_looking_swaps_never_loads
#[test]
fn test_a_repinned_v2_payload_with_valid_looking_swaps_never_loads() {
    use pietto_project_base::_project::project_compiled_schema::PARAMETERIZED_FORMAT;
    for target in TARGETS {
        let built = build(&artifact(&super::common::parameterized_outcome(
            target, "bind",
        )));
        let description = &built.root.description;
        let of = |kind: &str| -> Vec<Record> {
            description
                .records()
                .filter(|r| r.address.kind == kind)
                .cloned()
                .collect()
        };
        let (parameters, reads, uses) = (of("parameter"), of("parameter_read"), of("native_use"));
        let (low, label) = (&parameters[0], &parameters[1]);
        let (first, second) = (&uses[0], &uses[1]);
        let Value::Int(index) = field(first, "index") else {
            panic!("an index")
        };
        let forgeries: Vec<(&str, Vec<Record>)> = vec![
            // label NULL becomes illegal, which its own port type still reads.
            (
                "not_null_label",
                vec![set(label, "nullable", Value::Bool(false))],
            ),
            ("float_low", vec![set(low, "tag", text("Float"))]),
            (
                "read_of_label",
                vec![set(
                    &reads[0],
                    "parameter",
                    Value::Address(label.address.clone()),
                )],
            ),
            (
                "server_index",
                vec![set(first, "index", Value::Int(index + 1))],
            ),
            (
                "swapped_occurrences",
                vec![
                    set(first, "slot", field(second, "slot").clone()),
                    set(second, "slot", field(first, "slot").clone()),
                ],
            ),
            (
                "swapped_ordinals",
                vec![
                    set(low, "ordinal", Value::Int(1)),
                    set(label, "ordinal", Value::Int(0)),
                ],
            ),
        ];
        for (name, changed) in forgeries {
            let word = match name {
                "not_null_label" => "COMPILED_PORT_TYPE",
                "float_low" => "COMPILED_PHYSICAL_DOMAIN",
                "read_of_label" => "COMPILED_OPERATOR_TYPE",
                "server_index" => "COMPILED_PLAN_USES",
                "swapped_occurrences" if target == "postgres" => "COMPILED_PLAN_USES",
                "swapped_occurrences" => "COMPILED_EMISSION_PARAMETER_INVENTORY",
                _ => "COMPILED_PARAMETER",
            };
            let forged = forged(description, |r| {
                Some(
                    changed
                        .iter()
                        .find(|c| c.address == r.address)
                        .unwrap_or(r)
                        .clone(),
                )
            });
            let raw = encode(&forged).unwrap_or_else(|e| panic!("{}", e.0));
            assert_eq!(format_of(&raw), PARAMETERIZED_FORMAT);
            let pin = content_pin(&raw).unwrap_or_else(|e| panic!("{}", e.0));
            assert_eq!(
                (
                    name,
                    loaded_refusal(&raw, &pin, &forged.producer, &forged.compatibility).as_str()
                ),
                (name, word)
            );
            // The caller's own pin names the original bytes only.
            assert_eq!(
                loaded_refusal(&raw, &built.pin, &built.producer, &built.compatibility),
                "COMPILED_CONTENT_PIN"
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_forged_mysql_qualify_relabelled_where_fails_every_reader
///
/// The loading half (the only test of the compiled row stage law, `ROW_SHAPE`), on an honest QUALIFY
/// body of both targets: its qualify row relabelled `where`, re-pinned, never loads, as only a
/// window feeds a qualify. The forged-cell half is the `cells` rows' class.
#[test]
fn test_a_forged_mysql_qualify_relabelled_where_fails_every_reader() {
    for target in TARGETS {
        let (contract, policy) = join_contract(target);
        let source = format!(
            "shape Row:\n    id: Int\n    key: Int | None\n\
             source lhs: Row = {target}.table(\"lhs\")\nsource rhs: Row = {target}.table(\"rhs\")\n\
             query result:\n    from lhs\n    inner join rhs on lhs.id == rhs.id\n    select:\n\
             \x20       id = lhs.id\n        r = row_number() window(order by lhs.id)\n\
             \x20   qualify row_number() window(order by lhs.id) <= 2\n"
        );
        let built = built_from(&source, &contract, policy);
        let description = &built.root.description;
        let is_qualify =
            |r: &Record| r.address.kind == "row" && *field(r, "stage") == text("qualify");
        assert_eq!(
            description.records().filter(|r| is_qualify(r)).count(),
            1,
            "{target}"
        );
        let relabelled = forged(description, |r| {
            Some(if is_qualify(r) {
                set(r, "stage", text("where"))
            } else {
                r.clone()
            })
        });
        assert_eq!(load_refusal(&relabelled), "COMPILED_ROW_SHAPE", "{target}");
    }
}

/// `load_compiled(raw, expected_pin=content_pin(raw), accepted_producer=, accepted_compatibility=)`
/// of `forged`'s bytes: its `CompiledError` text (any other outcome is a failure).
fn load_refusal(forged: &Description) -> String {
    let raw = encode(forged).unwrap_or_else(|e| panic!("{}", e.0));
    let pin = content_pin(&raw).unwrap_or_else(|e| panic!("{}", e.0));
    match load_compiled(
        &raw,
        &pin,
        &forged.producer,
        &forged.compatibility,
        &supported(),
        std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
        &ExecArtifactPortImpl,
    ) {
        Ok(_) => panic!("loaded"),
        Err(SchemaError::Compiled(error)) => error.0,
        Err(other) => panic!("not a CompiledError: {other:?}"),
    }
}

/// `_parameterized(directory, target, "preserve")`'s fixture item: (source, contract, policy).
fn preserve_item(
    target: &str,
) -> (
    String,
    String,
    pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
) {
    use super::common::{document, get, s};
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy as P;
    let doc = document();
    let item = get(&doc, &format!("parameters/{target}/preserve"));
    let policy = match s(get(item, "policy")).as_str() {
        "bind_safe_literals" => P::BindSafeLiterals,
        _ => P::PreserveLiterals,
    };
    (s(get(item, "source")), s(get(item, "contract")), policy)
}

fn built_from(
    source: &str,
    contract: &str,
    policy: pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy,
) -> CompiledBuild {
    let outcome = emission(source, contract, policy);
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    build(&artifact(&outcome))
}

/// tests/test_execution_compiled_bundle.py::test_only_the_entry_query_and_its_lets_read_the_header
#[test]
fn test_only_the_entry_query_and_its_lets_read_the_header() {
    use super::common::{literals, named, text as py_text};
    use crate::forge::int;
    use pietto_exec::_project::project_execution_template::{
        bind_values, prepare_compiled_template,
    };
    for target in TARGETS {
        // A let's read travels in the v2 root and binds.
        let built = build(&artifact(&super::common::parameterized_outcome(
            target, "let_bind",
        )));
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            &ExecArtifactPortImpl,
        )
        .expect("loaded");
        let template = prepare_compiled_template(&root, &supported()).expect("template");
        let header = named(&template, &[int(4), py_text("x")]);
        let bound = bind_values(&template, &literals(&template), Some(&header)).expect("bound");
        assert_eq!(
            bound.artifact.fields().rendered().sql,
            template.artifact.fields().rendered().sql
        );
        let expected = if target == "postgres" {
            vec![int(4), int(3), py_text("x"), int(1)]
        } else {
            vec![int(4), int(3), py_text("x"), int(4), int(1), int(4)]
        };
        assert_eq!(format!("{:?}", bound.arguments), format!("{expected:?}"));

        // A re-pinned root that moves a read into another declaration: `t` now reads `low`,
        // the entry reads the literal.
        let (source, contract, policy) = preserve_item(target);
        let two = source
            .replace(
                "query result(",
                "table t:\n    from rows\n    where plain > 5\n    select:\n        id\n        plain\nquery result(",
            )
            .replace("    from rows\n    where id > low", "    from t\n    where id > low");
        let description = built_from(&two, &contract, policy).root.description.clone();
        let all = records(&description);
        let gt = Value::Tuple(vec![text("comparison"), text(">")]);
        let reads_parameter = |r: &Record| {
            items(field(r, "operands"))
                .iter()
                .any(|o| matches!(o, Value::Address(a) if a.kind == "parameter_read"))
        };
        let table = of_kind(&all, "declaration")
            .into_iter()
            .filter(|r| *field(r, "label") == text("t"))
            .collect::<Vec<_>>();
        let [table] = table[..] else {
            panic!("one `t`")
        };
        let comparisons: Vec<&Record> = of_kind(&all, "operation")
            .into_iter()
            .filter(|r| *field(r, "operator") == gt)
            .collect();
        let outer: Vec<_> = comparisons.iter().filter(|r| reads_parameter(r)).collect();
        let owned_by_t = |r: &Record| {
            of_kind(&all, "row").iter().any(|u| {
                *field(u, "owner") == Value::Address(table.address.clone())
                    && *field(u, "predicate") == Value::Address(r.address.clone())
            })
        };
        let inner: Vec<_> = comparisons.iter().filter(|r| owned_by_t(r)).collect();
        let ([outer], [inner]) = (&outer[..], &inner[..]) else {
            panic!("one outer and one inner comparison")
        };
        let read = items(field(outer, "operands"))
            .iter()
            .find(|o| matches!(o, Value::Address(a) if a.kind == "parameter_read"))
            .expect("read")
            .clone();
        let leaf = items(field(inner, "operands"))[1].clone();
        let outer_first = items(field(outer, "operands"))[0].clone();
        let inner_first = items(field(inner, "operands"))[0].clone();
        let swapped = forged(&description, |r| {
            Some(if r.address == outer.address {
                set(
                    r,
                    "operands",
                    Value::Tuple(vec![outer_first.clone(), leaf.clone()]),
                )
            } else if r.address == inner.address {
                set(
                    r,
                    "operands",
                    Value::Tuple(vec![inner_first.clone(), read.clone()]),
                )
            } else {
                r.clone()
            })
        });

        // `t` aggregates the entry's `low + 1`. Records of two kinds may come in either order,
        // so moving the aggregate last lets the entry's row walk the shared operation first; `t`
        // must still be refused.
        let prefix = source.split("query result(").next().expect("prefix");
        let grouped = format!(
            "{prefix}table t:\n    from rows\n    group by plain\n    select:\n        plain\n        n = max(id)\nquery result(low: Int):\n    from t\n    where n > low + 1\n    select:\n        plain\n"
        );
        let ordered = built_from(&grouped, &contract, policy)
            .root
            .description
            .clone();
        let all = records(&ordered);
        let shared: Vec<_> = of_kind(&all, "operation")
            .into_iter()
            .filter(|r| reads_parameter(r))
            .collect();
        let ([shared], [value], [aggregate]) = (
            &shared[..],
            &of_kind(&all, "aggregate_value")[..],
            &of_kind(&all, "aggregate")[..],
        ) else {
            panic!("one shared operation, aggregate value and aggregate")
        };
        let moved = Description {
            members: (ordered.members.iter())
                .map(|(member, records)| {
                    let mut kept: Vec<Record> = (records.iter())
                        .filter(|r| r.address != aggregate.address)
                        .map(|r| {
                            if r.address == value.address {
                                set(
                                    r,
                                    "arguments",
                                    Value::Tuple(vec![Value::Address(shared.address.clone())]),
                                )
                            } else {
                                r.clone()
                            }
                        })
                        .collect();
                    if member == "structure" {
                        kept.push((*aggregate).clone());
                    }
                    (member.clone(), kept)
                })
                .collect(),
            ..(*ordered).clone()
        };
        for forged in [swapped, moved] {
            assert_eq!(
                load_refusal(&forged),
                "COMPILED_PARAMETER_OWNER",
                "{target}"
            );
        }
    }
}

/// tests/test_execution_compiled_bundle.py::test_header_reads_inside_capturing_lets_round_trip_and_bind_in_order
#[test]
fn test_header_reads_inside_capturing_lets_round_trip_and_bind_in_order() {
    use super::common::{document, get, literals, named, s};
    use crate::forge::int;
    use pietto_exec::_project::project_execution_template::{
        bind_values, prepare_compiled_template,
    };
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_project_base::_project::project_compiled_schema::{PARAMETERIZED_FORMAT, decode};
    let doc = document();
    for target in TARGETS {
        let item = get(&doc, &format!("captures/{target}"));
        assert_eq!(s(get(item, "policy")), "bind_safe_literals");
        let outcome = emission(
            &s(get(item, "source")),
            &s(get(item, "contract")),
            ProjectSQLLiteralPolicy::BindSafeLiterals,
        );
        assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
        let live = artifact(&outcome);
        let built = build(&live);
        assert_eq!(format_of(&built.payload), PARAMETERIZED_FORMAT);
        let decoded = decode(&built.payload).unwrap_or_else(|e| panic!("decode: {}", e.0));
        assert_eq!(
            encode(&decoded).unwrap_or_else(|e| panic!("{}", e.0)),
            built.payload
        );
        let root = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            std::sync::Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            &ExecArtifactPortImpl,
        )
        .expect("loaded");
        let template = prepare_compiled_template(&root, &supported()).expect("template");
        assert_eq!(
            template.artifact.fields().rendered().sql,
            live.fields().rendered().sql
        );
        let header: Vec<_> = (template.parameters.iter())
            .map(|p| (p.name.as_str(), p.nullable))
            .collect();
        assert_eq!(header, [("cut", false), ("hi", true)]);
        let postgres = target == "postgres";
        // PostgreSQL: hi=$1 (let later), 100=$2, cut=$3 (ON, let matched), hi again; MySQL:
        // one marker per read in rendering order.
        for (values, arguments) in [
            (
                [int(3), int(7)],
                if postgres {
                    vec![int(7), int(100), int(3)]
                } else {
                    vec![int(7), int(100), int(3), int(3), int(7)]
                },
            ),
            (
                [int(3), PyValue::None],
                if postgres {
                    vec![PyValue::None, int(100), int(3)]
                } else {
                    vec![PyValue::None, int(100), int(3), int(3), PyValue::None]
                },
            ),
        ] {
            let header = named(&template, &values);
            let bound = bind_values(&template, &literals(&template), Some(&header)).expect("bound");
            assert_eq!(
                bound.artifact.fields().rendered().sql,
                template.artifact.fields().rendered().sql
            );
            assert_eq!(format!("{:?}", bound.arguments), format!("{arguments:?}"));
        }
        // A re-pinned root whose first two native uses trade slots is refused.
        let description = &built.root.description;
        let uses: Vec<Record> = (description.records())
            .filter(|r| r.address.kind == "native_use")
            .take(2)
            .cloned()
            .collect();
        let [first, second] = &uses[..] else {
            panic!("two native uses")
        };
        let forged = forged(description, |r| {
            Some(if r.address == first.address {
                set(r, "slot", field(second, "slot").clone())
            } else if r.address == second.address {
                set(r, "slot", field(first, "slot").clone())
            } else {
                r.clone()
            })
        });
        let raw = encode(&forged).unwrap_or_else(|e| panic!("{}", e.0));
        let pin = content_pin(&raw).unwrap_or_else(|e| panic!("{}", e.0));
        // `pytest.raises(wire.CompiledError)` around load and template: either refuses.
        loaded_refusal(&raw, &pin, &forged.producer, &forged.compatibility);
    }
}

/// tests/test_execution_compiled_bundle.py::test_a_parameter_read_fact_keeps_its_proven_int_range
#[test]
fn test_a_parameter_read_fact_keeps_its_proven_int_range() {
    use super::common::text as py_text;
    use crate::forge::int;
    use pietto_emit::_project::forge_hooks::{original, patch};
    use pietto_emit::_project::project_sql_emission_rows::{
        ParameterRealization, Realization, parameter_realization,
    };
    use pietto_emit::ports::CompletionPortImpl as Port;
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pietto_plan::_project::project_sql_plan::Raised;
    use pietto_project_core::_project::project_completed_semantics::{
        derive_compiled_semantics, verify_compiled_semantics,
    };
    use std::sync::Arc;

    fn narrowed(
        family: &str,
        tag: &str,
        nullable: bool,
        bound: bool,
        value: &PyValue,
        decimal: Option<(i64, i64)>,
    ) -> Result<Arc<Realization>, Raised> {
        let found = original("physical.parameter_realization", || {
            parameter_realization(family, tag, nullable, bound, value, decimal)
        })?;
        if found.tag != "Int" {
            return Ok(found);
        }
        Ok(Arc::new(Realization {
            proven_int_range: Some((0, 0)),
            ..(*found).clone()
        }))
    }

    let built = build(&artifact(&super::common::parameterized_outcome(
        "postgres", "preserve",
    )));
    let root = &built.root;
    let derive =
        |low: i64| derive_compiled_semantics(&Port, root, &[], Some(&[int(low), py_text("x")]));
    let derived = derive(1).expect("derived");
    verify_compiled_semantics(&Port, &derived).expect("verified");
    // `above = low + 1` leaves the Int carrier for the largest value.
    assert_category(derive(i64::MAX).map(|_| ()), "PHYSICAL_DOMAIN");
    // A derivation whose Int read claims a narrower proof than its value passes its own
    // arithmetic check, so only the verifier can refuse it.
    let forged = {
        let _patch = patch::<ParameterRealization>("physical.parameter_realization", narrowed);
        derive(i64::MAX).expect("forged")
    };
    assert_category(
        verify_compiled_semantics(&Port, &forged),
        "SEMANTIC_REALIZATION",
    );
}

/// tests/test_execution_compiled_bundle.py::test_a_window_parameter_argument_is_tied_to_its_own_read
///
/// inject (stub): the widened `windowing.count_realization` is pietto-emit's `forge-hooks`
/// replacement of the same name.
#[test]
fn test_a_window_parameter_argument_is_tied_to_its_own_read() {
    use super::common::{document, get, s};
    use crate::forge::int;
    use pietto_compiled::_project::project_compiled_verification::verify_export;
    use pietto_emit::_project::forge_hooks::{original, patch};
    use pietto_emit::_project::project_sql_emission_rows::{Realization, str_value};
    use pietto_emit::_project::project_sql_emission_windows::{
        CountRealization, count_realization,
    };
    use pietto_emit::ports::CompletionPortImpl as Port;
    use pietto_exec::py::ArtifactFields;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_project_core::_project::project_completed_semantics::{
        derive_compiled_semantics, verify_compiled_semantics,
    };
    use std::sync::Arc;

    const WINDOW_COUNTS: &str = "query result(k: Int, b: Int):\n    from rows\n    select:\n        id\n        a = lag(id, k) window(order by id)\n        n = ntile(b) window(order by id)\n";

    fn widened(
        family: &str,
        role: &str,
        bound: bool,
        value: Option<i64>,
    ) -> Option<Arc<Realization>> {
        let found = original("windowing.count_realization", || {
            count_realization(family, role, bound, value)
        });
        let found = match found {
            Some(found) if !bound => found,
            other => return other,
        };
        let mut domain = found.domain.clone();
        domain.insert("min".to_owned(), str_value("0"));
        Some(Arc::new(Realization {
            domain,
            proven_int_range: Some((0, (1 << 31) - 1)),
            ..(*found).clone()
        }))
    }

    // `probe.parameterized_fixture("postgres", WINDOW_COUNTS)`: the published fixture's header
    // with this body; the contract is every default PostgreSQL parameterized fixture's.
    let doc = document();
    let published = s(get(get(&doc, "fixture/postgres"), "source"));
    let header = published.split("table result:").next().expect("header");
    let contract = s(get(get(&doc, "windows/postgres"), "contract"));
    let outcome = emission(
        &format!("{header}{WINDOW_COUNTS}"),
        &contract,
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let live = artifact(&outcome);
    let ArtifactFields::Project(base) = live.fields() else {
        panic!("a live artifact")
    };
    let built = build(&live);
    let description = &built.root.description;
    let all = records(description);
    let values = of_kind(&all, "window_value");
    let (first, second) = (values[0].clone(), values[1].clone());
    let [value, offset] = items(field(&first, "arguments")) else {
        panic!("two lag arguments")
    };
    let [bucket] = items(field(&second, "arguments")) else {
        panic!("one ntile argument")
    };
    let (offset_read, bucket_read) = (&items(offset)[1], &items(bucket)[1]);
    assert_eq!(
        (&items(offset)[0], &items(bucket)[0]),
        (&text("offset"), &text("bucket"))
    );
    assert_eq!(at(&all, offset_read).address.kind, "parameter_read");
    assert_eq!(at(&all, bucket_read).address.kind, "parameter_read");
    let argument = |name: &str, read: &Value| Value::Tuple(vec![text(name), read.clone()]);
    let one_sided = |r: &Record| {
        Some(if r.address == first.address {
            let changed = vec![value.clone(), argument("offset", bucket_read)];
            set(r, "arguments", Value::Tuple(changed))
        } else {
            r.clone()
        })
    };
    let swapped = |r: &Record| {
        if r.address == second.address {
            let changed = vec![argument("bucket", offset_read)];
            return Some(set(r, "arguments", Value::Tuple(changed)));
        }
        one_sided(r)
    };
    // A valid-looking read of the other count parameter: the two reads trade places, so each
    // keeps one reader and only the export sees the swap.
    assert_category(
        verify_export(
            &forged(description, swapped),
            &base.arena,
            base,
            None,
            None,
            &ExecArtifactPortImpl,
        ),
        "EXPORT_WINDOW_PARAMETER",
    );
    // A one-sided swap leaves a header read outside every expression.
    assert_category(
        verify_description(&forged(description, one_sided), &ExecArtifactPortImpl),
        "PARAMETER_OWNER",
    );
    let header = of_kind(&all, "parameter")[0].clone();
    let nullable = replaced(description, &set(&header, "nullable", Value::Bool(true)));
    assert_category(
        verify_description(&nullable, &ExecArtifactPortImpl),
        "WINDOW_PARAMETER",
    );
    let root = &built.root;
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let derive = |bound: Option<&[PyValue]>| derive_compiled_semantics(&Port, root, &[], bound);
    let derived = derive(Some(&[int(1), int(1)])).expect("derived");
    verify_compiled_semantics(&Port, &derived).expect("verified");
    assert_category(
        derive(Some(&[int(0), int(0)])).map(|_| ()),
        "PHYSICAL_DOMAIN",
    );
    // The template's bucket interval claims 0: only the verifier refuses it.
    let forged = {
        let _patch = patch::<CountRealization>("windowing.count_realization", widened);
        derive(None).expect("forged")
    };
    assert_category(
        verify_compiled_semantics(&Port, &forged),
        "SEMANTIC_REALIZATION",
    );
}

/// tests/test_execution_compiled_bundle.py::test_compiled_literal_ancestry_retains_new_expression_parent_kinds
///
/// Python drives `_Export.literal_records` over hand-made sites under a `ConditionalExpr`,
/// a `MembershipExpr` and a `CastExpr`; here those parents come from source text and the
/// exported `site` records carry the oracle's ancestry (0.2.3, both targets).
#[test]
fn test_compiled_literal_ancestry_retains_new_expression_parent_kinds() {
    for target in TARGETS {
        let source = format!(
            "shape Row:\n    id: Int\n    key: Int | None\n\
             source lhs: Row = {target}.table(\"lhs\")\nsource rhs: Row = {target}.table(\"rhs\")\n\
             query result:\n    from lhs\n    inner join rhs on lhs.id == rhs.id\n    select:\n\
             \x20       conditional = lhs.id if True else lhs.key\n\
             \x20       membership = lhs.id not in (1, 2)\n        floating = Float(1)\n"
        );
        let (contract, policy) = join_contract(target);
        let outcome = emission(&source, &contract, policy);
        assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.blockers);
        let built = build(&artifact(&outcome));
        let records = records(&built.root.description);
        let mut sites = of_kind(&records, "site");
        sites.sort_by_key(|r| r.address.position);
        let ancestry: Vec<_> = sites.iter().map(|r| field(r, "ancestry").clone()).collect();
        let step = |name: &str, position: i64| {
            Value::Tuple(vec![Value::Tuple(vec![text(name), Value::Int(position)])])
        };
        assert_eq!(
            ancestry,
            [
                step("call", 0),
                step("call", 0),
                step("conditional", 1),
                step("membership", 1),
                step("membership", 2),
                step("cast", 0),
            ],
            "{target}"
        );
    }
}

/// The division, remainder and E4 float rows' forge-hooks seams (`_division_cells_opened`,
/// `_remainder_cells_opened`, the E4 cell and operand laws).
mod cells {
    use std::sync::Arc;

    use pietto_ast::ast_nodes::Ast;
    use pietto_compiled::_project::project_compiled_loading::load_compiled;
    use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_emit::_project::forge_hooks::{Patch, patch};
    use pietto_emit::_project::project_sql_emission::EmissionOutcome;
    use pietto_emit::_project::project_sql_emission_rows::{
        _planned, PlanCells, Realization, RowValue, StageColumns, mysql_compiled_cells,
    };
    use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
    use pietto_exec::_project::project_execution_template::{
        ExecutionTemplate, prepare_compiled_template, prepare_live_template,
    };
    use pietto_exec::ports::ExecArtifactPortImpl;
    use pietto_plan::_project::project_sql_plan::Raised;
    use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef};
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use pietto_project_base::_project::project_compiled_schema::{
        SchemaError, content_pin, decode,
    };
    use pietto_project_core::_project::model::CompiledProjectInput;
    use pietto_project_core::_project::project_completed_semantics::_CompiledRecords;

    use super::super::common::{build, document, get, policy, s};
    use crate::forge::{artifact, emission, supported, try_bind};

    type Cells =
        fn(&Ast, &ProjectSQLPlan, &[Option<&Arc<ProjectSQLPlanRef>>], &StageColumns) -> PlanCells;
    type Law = fn(&Realization, &Realization) -> bool;
    type Operands = fn(&[&Realization]) -> bool;

    /// `opened`: every Int `/` item of the stage is a cell.
    fn opened(
        ast: &Ast,
        plan: &ProjectSQLPlan,
        items: &[Option<&Arc<ProjectSQLPlanRef>>],
        _: &StageColumns,
    ) -> PlanCells {
        (items.iter().flatten())
            .filter_map(|item| match _planned(plan, item) {
                Some(X::ProjectSQLBinary(binary)) if ast.get(binary.expression).operator == "/" => {
                    Some(binary.r#ref.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn any_law(_: &Realization, _: &Realization) -> bool {
        true
    }

    fn any_operands(_: &[&Realization]) -> bool {
        true
    }

    /// `_division_cells_opened(patch)`.
    fn cells_opened() -> [Patch; 3] {
        [
            patch("rows.mysql_division_cells", opened as Cells),
            patch("rows.mysql_division_law", any_law as Law),
            patch(
                "verification._mysql_division_operands",
                any_operands as Operands,
            ),
        ]
    }

    /// `division_world(tmp, "mysql", ...)` of the dumped item `key`.
    fn world(key: &str) -> Arc<EmissionOutcome> {
        let doc = document();
        let item = get(&doc, key);
        emission(
            &s(get(item, "source")),
            &s(get(item, "contract")),
            policy(get(item, "policy")),
        )
    }

    /// `_numeric_loaded(artifact)`.
    fn loaded(outcome: &EmissionOutcome) -> Arc<CompiledProjectInput> {
        let built = build(&artifact(outcome));
        load_compiled(
            &built.payload,
            &content_pin(&built.payload).expect("pin"),
            &built.producer,
            &built.compatibility,
            &supported(),
            Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            &ExecArtifactPortImpl,
        )
        .unwrap_or_else(|e| panic!("load_compiled: {e:?}"))
    }

    /// `emit_compiled(loaded, ())`'s refusal as (class, message).
    fn replay_refusal(root: &Arc<CompiledProjectInput>) -> (String, String) {
        match emit_compiled(root, &[], None, &ExecArtifactPortImpl) {
            Ok(_) => panic!("compiled replay accepted"),
            Err(SchemaError::Compiled(error)) => ("CompiledError".to_owned(), error.0),
            Err(SchemaError::Raised(class, message)) => (class.to_owned(), message.to_string()),
            Err(SchemaError::Python(class)) => (class.to_owned(), String::new()),
        }
    }

    fn raised<T>(result: Result<T, Raised>) -> (String, String) {
        match result {
            Ok(_) => panic!("accepted"),
            Err(raised) => (raised.class.to_owned(), raised.message.to_string()),
        }
    }

    /// The dumped `_DIVISION_FORGED` shapes (`division/<shape>` keys).
    fn forged_shapes() -> Vec<String> {
        let doc = document();
        let pyvalue::json::Value::Object(pairs) = &doc else {
            panic!("an object")
        };
        (pairs.iter())
            .filter_map(|(key, _)| match key {
                pyvalue::json::Key::Str(key) => {
                    key.as_str()?.strip_prefix("division/").map(str::to_owned)
                }
                _ => None,
            })
            .collect()
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_division_cells_fail_every_reader
    ///
    /// Each shape emitted under `_division_cells_opened` has an artifact; once the law is back,
    /// plain verification refuses it, the live template raises `BINDING_ARTIFACT`, and compiled
    /// replay and its template refuse `COMPILED_PHYSICAL_DOMAIN`. The pure-boundary and
    /// `decode_public` halves are Python test-side readers (not ported).
    #[test]
    fn test_forged_mysql_division_cells_fail_every_reader() {
        let shapes = forged_shapes();
        assert_eq!(shapes.len(), 18, "the dumped _DIVISION_FORGED");
        for shape in &shapes {
            let (outcome, root) = {
                let _opened = cells_opened();
                let outcome = world(&format!("division/{shape}"));
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    outcome.blockers
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            let live = outcome.artifact.clone().expect("an artifact");
            let base = live.base().expect("a base");
            assert!(
                !verify_project_sql_emission(&live, &base.request).verified(),
                "{shape}"
            );
            let template = prepare_live_template(&artifact(&outcome), None, None, &supported());
            assert_eq!(
                raised(template),
                ("BindingError".to_owned(), "BINDING_ARTIFACT".to_owned()),
                "{shape}"
            );
            let physical = (
                "CompiledError".to_owned(),
                "COMPILED_PHYSICAL_DOMAIN".to_owned(),
            );
            assert_eq!(replay_refusal(&root), physical, "{shape}");
            assert_eq!(
                raised(prepare_compiled_template(&root, &supported())),
                physical,
                "{shape}"
            );
        }
    }

    /// tests/test_execution_compiled_bundle.py::test_each_mysql_division_law_refuses_alone
    ///
    /// With the other law taking any operands, each still refuses: `b / 1` stays main's PIE-B1003
    /// refusal, its forged bundle's replay raises `COMPILED_PHYSICAL_DOMAIN` (the shared law open)
    /// or the ValueError `integer division or remainder` (verification's own law open), and the
    /// genuine `100 / b` binds -5 through neither template (`BINDING_INVALID`).
    #[test]
    fn test_each_mysql_division_law_refuses_alone() {
        for law in ["shared", "own"] {
            let root = {
                let _opened = cells_opened();
                let forged = world("division/bigint_by_one");
                assert!(forged.artifact.is_some(), "{law}: {:?}", forged.blockers);
                loaded(&forged)
            };
            let genuine = world("division_cell/r08_literal_by_bigint");
            assert!(genuine.artifact.is_some(), "{law}: {:?}", genuine.blockers);
            let (_patch, expected) = if law == "shared" {
                (
                    patch(
                        "verification._mysql_division_operands",
                        any_operands as Operands,
                    ),
                    ("CompiledError", "COMPILED_PHYSICAL_DOMAIN"),
                )
            } else {
                (
                    patch("rows.mysql_division_law", any_law as Law),
                    ("ValueError", "integer division or remainder"),
                )
            };
            let outcome = world("division/bigint_by_one");
            let blockers: Vec<_> = (outcome.blockers.iter())
                .map(|b| (b.code.as_str(), b.detail.as_str()))
                .collect();
            assert_eq!(
                blockers,
                [("PIE-B1003", "binary_operator_not_admitted")],
                "{law}"
            );
            let (class, message) = replay_refusal(&root);
            assert!(
                class == expected.0 || (expected.0 == "ValueError" && class == "CompiledError"),
                "{law}: {class}"
            );
            assert_eq!(message, expected.1, "{law}");
            let templates: [Arc<ExecutionTemplate>; 2] = [
                prepare_live_template(&artifact(&genuine), None, None, &supported())
                    .expect("live template"),
                prepare_compiled_template(&loaded(&genuine), &supported())
                    .expect("compiled template"),
            ];
            for template in &templates {
                let refused = raised(try_bind(template, &[-5]));
                assert_eq!(
                    refused,
                    ("BindingError".to_owned(), "BINDING_INVALID".to_owned()),
                    "{law}"
                );
            }
        }
    }

    /// `opened` of `_remainder_cells_opened`: every `%` item of the stage is a cell.
    fn remainders(
        ast: &Ast,
        plan: &ProjectSQLPlan,
        items: &[Option<&Arc<ProjectSQLPlanRef>>],
        _: &StageColumns,
    ) -> PlanCells {
        (items.iter().flatten())
            .filter_map(|item| match _planned(plan, item) {
                Some(X::ProjectSQLBinary(binary)) if ast.get(binary.expression).operator == "%" => {
                    Some(binary.r#ref.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_remainder_cells_fail_every_reader
    ///
    /// Signed integer remainders, including narrow operands, now replay without
    /// overrides. Opening the cell matcher alone still forges the three Float
    /// neighbours. All readers must reject those artifacts once it is restored.
    #[test]
    fn test_forged_mysql_remainder_cells_fail_every_reader() {
        let doc = document();
        let pyvalue::json::Value::Object(pairs) = &doc else {
            panic!("an object")
        };
        let shapes: Vec<String> = (pairs.iter())
            .filter_map(|(key, _)| match key {
                pyvalue::json::Key::Str(key) => {
                    key.as_str()?.strip_prefix("remainder/").map(str::to_owned)
                }
                _ => None,
            })
            .collect();
        assert_eq!(shapes.len(), 10, "the dumped _REMAINDER_FORGED");
        for shape in &shapes {
            let key = format!("remainder/{shape}");
            if !shape.starts_with("float_") {
                let outcome = world(&key);
                let live = outcome.artifact.as_ref().expect("integer remainder");
                let base = live.base().expect("a base");
                assert!(
                    verify_project_sql_emission(live, &base.request).verified(),
                    "{shape}"
                );
                prepare_live_template(&artifact(&outcome), None, None, &supported())
                    .unwrap_or_else(|e| panic!("{shape}: prepare_live_template: {e:?}"));
                let root = loaded(&outcome);
                let replayed = emit_compiled(&root, &[], None, &ExecArtifactPortImpl)
                    .unwrap_or_else(|e| panic!("{shape}: emit_compiled: {e:?}"));
                assert_eq!(replayed.0.rendered.sql, base.rendered.sql, "{shape}");
                prepare_compiled_template(&root, &supported())
                    .unwrap_or_else(|e| panic!("{shape}: prepare_compiled_template: {e:?}"));
                continue;
            }
            assert!(world(&key).artifact.is_none(), "{shape}");
            let (outcome, root, payload) = {
                let _opened = patch("rows.mysql_remainder_cells", remainders as Cells);
                let outcome = world(&key);
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    outcome.blockers
                );
                let root = loaded(&outcome);
                (outcome.clone(), root, build(&artifact(&outcome)).payload)
            };
            let live = outcome.artifact.clone().expect("an artifact");
            let base = live.base().expect("a base");
            assert!(
                !verify_project_sql_emission(&live, &base.request).verified(),
                "{shape}"
            );
            let template = prepare_live_template(&artifact(&outcome), None, None, &supported());
            assert_eq!(
                raised(template),
                ("BindingError".to_owned(), "BINDING_ARTIFACT".to_owned()),
                "{shape}"
            );
            let description = decode(&payload).expect("decode");
            let records: _CompiledRecords = (description.records())
                .map(|record| (Arc::new(record.address.clone()), Arc::new(record.clone())))
                .collect();
            let entry = &records[&description.query];
            let cells = mysql_compiled_cells(&records, entry).expect("mysql_compiled_cells");
            assert!(cells.2.is_empty(), "{shape}: {:?}", cells.2);
            let physical = (
                "CompiledError".to_owned(),
                "COMPILED_PHYSICAL_DOMAIN".to_owned(),
            );
            assert_eq!(replay_refusal(&root), physical, "{shape}");
            assert_eq!(
                raised(prepare_compiled_template(&root, &supported())),
                physical,
                "{shape}"
            );
        }
    }

    /// The E4 world of the dumped item `key` (`float_world`/`e4_world`, every module it writes):
    /// the kit's `emission` over several modules.
    fn e4(key: &str) -> Arc<EmissionOutcome> {
        use pietto_emit::_project::project_sql_emission_cli::{
            _emit_owner, _prepare_emission_context,
        };
        use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
        use pietto_project_core::_project::module_catalog::occ_def_name;
        let doc = document();
        let item = get(&doc, key);
        let pyvalue::json::Value::Object(modules) = get(item, "files") else {
            panic!("{key}: files")
        };
        let contract = s(get(item, "contract"));
        let mut files: Vec<(String, String)> = (modules.iter())
            .map(|(name, text)| match name {
                pyvalue::json::Key::Str(name) => {
                    (name.as_str().expect("UTF-8").to_owned(), s(text))
                }
                _ => panic!("a module name"),
            })
            .collect();
        files.push(("contract.json".to_owned(), contract));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_str()))
            .collect();
        let root = crate::forge::project(&files);
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("no emission context for {key}")
        };
        let owners: Vec<_> = (context.owners.iter())
            .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
            .collect();
        assert_eq!(owners.len(), 1, "{key}: probe selection is not unique");
        let Outcome::EmissionOutcome(outcome) = _emit_owner(
            &context,
            owners[0],
            "mysql",
            policy(get(item, "policy")),
            false,
        ) else {
            panic!("not an emission outcome")
        };
        outcome
    }

    type FloatCell = fn(&Ast, &ProjectSQLPlan, &X, &[RowValue]) -> bool;
    type FloatShape = fn(&Ast, &[RowValue], bool) -> bool;
    type FloatJoin = fn(&Ast, &ProjectSQLPlan, &X) -> bool;
    type FloatSelect = fn(&Ast, &ProjectSQLPlan) -> bool;

    fn any_cell(_: &Ast, _: &ProjectSQLPlan, _: &X, _: &[RowValue]) -> bool {
        true
    }

    fn any_shape(_: &Ast, _: &[RowValue], _: bool) -> bool {
        true
    }

    fn any_join(_: &Ast, _: &ProjectSQLPlan, _: &X) -> bool {
        true
    }

    fn any_select(_: &Ast, _: &ProjectSQLPlan) -> bool {
        true
    }

    fn blockers(outcome: &EmissionOutcome) -> Vec<(String, String)> {
        (outcome.blockers.iter())
            .map(|b| (b.code.clone(), b.detail.clone()))
            .collect()
    }

    /// The dumped keys with `prefix`, the prefix stripped.
    fn shapes(prefix: &str) -> Vec<String> {
        let doc = document();
        let pyvalue::json::Value::Object(pairs) = &doc else {
            panic!("an object")
        };
        (pairs.iter())
            .filter_map(|(key, _)| match key {
                pyvalue::json::Key::Str(key) => {
                    key.as_str()?.strip_prefix(prefix).map(str::to_owned)
                }
                _ => None,
            })
            .collect()
    }

    /// Once the laws are back: plain verification refuses the artifact, the live template raises
    /// `BINDING_ARTIFACT`, and compiled replay and its template `COMPILED_PHYSICAL_DOMAIN`.
    fn every_later_reader_refuses(
        case: &str,
        outcome: &EmissionOutcome,
        root: &Arc<CompiledProjectInput>,
    ) {
        let live = outcome.artifact.clone().expect("an artifact");
        let base = live.base().expect("a base");
        assert!(
            !verify_project_sql_emission(&live, &base.request).verified(),
            "{case}"
        );
        let template = prepare_live_template(&artifact(outcome), None, None, &supported());
        assert_eq!(
            raised(template),
            ("BindingError".to_owned(), "BINDING_ARTIFACT".to_owned()),
            "{case}"
        );
        let physical = (
            "CompiledError".to_owned(),
            "COMPILED_PHYSICAL_DOMAIN".to_owned(),
        );
        assert_eq!(replay_refusal(root), physical, "{case}");
        assert_eq!(
            raised(prepare_compiled_template(root, &supported())),
            physical,
            "{case}"
        );
    }

    /// tests/test_execution_compiled_bundle.py::test_each_mysql_float_law_refuses_alone
    ///
    /// With emission's cell function taking every Float operation, plain verification's own
    /// operand law refuses the shape (PIE-B1008 `internal_plan_ast_correspondence`); with that law taking
    /// any operands, emission reports main's blockers (`E4_REFUSAL_BLOCKERS`).
    #[test]
    fn test_each_mysql_float_law_refuses_alone() {
        for shape in ["plus_literal", "double_negation"] {
            let key = format!("e4/{shape}");
            let outcome = {
                let _cell = patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell);
                e4(&key)
            };
            assert!(
                outcome.status == "BLOCKED" && outcome.artifact.is_none(),
                "{shape}"
            );
            let correspondence = vec![(
                "PIE-B1008".to_owned(),
                "internal_plan_ast_correspondence".to_owned(),
            )];
            assert_eq!(blockers(&outcome), correspondence, "{shape}");
            let _shape = patch("verification._mysql_float_shape", any_shape as FloatShape);
            let doc = document();
            let pyvalue::json::Value::Array(expected) = get(get(&doc, &key), "blockers") else {
                panic!("{shape}: blockers")
            };
            let expected: Vec<(String, String)> = (expected.iter())
                .map(|pair| match pair {
                    pyvalue::json::Value::Array(pair) => (s(&pair[0]), s(&pair[1])),
                    _ => panic!("a pair"),
                })
                .collect();
            assert_eq!(blockers(&e4(&key)), expected, "{shape}");
        }
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_float_cells_fail_every_later_reader
    ///
    /// Each `_E4_FORGED`/`_E4_PLACE_FORGED` shape, emitted while every Float operation is a cell,
    /// verification's operand law takes any operands and its E4B JOIN law any JOIN, has an
    /// artifact that every later reader refuses once the laws are back. The observation half
    /// (portable export, pure boundary) is a Python test-side reader (not ported).
    #[test]
    fn test_forged_mysql_float_cells_fail_every_later_reader() {
        let forged = [
            "plus_literal",
            "double_negation",
            "r07_order_by_id",
            "r08_limit",
            "r14_join",
            "r15_window",
            "coalesced",
            "upstream",
            "abs_of_operation",
            "let_beside",
            "set_operand",
            "unread_parameter",
        ];
        for shape in forged {
            let (outcome, root) = {
                let _patches = [
                    patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell),
                    patch("verification._mysql_float_shape", any_shape as FloatShape),
                    patch("verification._mysql_float_join", any_join as FloatJoin),
                ];
                let outcome = e4(&format!("e4/{shape}"));
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    blockers(&outcome)
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            every_later_reader_refuses(shape, &outcome, &root);
        }
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_float_neighbours_fail_every_later_reader
    ///
    /// Each `E4_NEIGHBOURS` shape, emitted while every SELECT list counts as a cell's
    /// (`rows.mysql_float_select`), has an artifact that every later reader refuses once the rule
    /// is back. The observation half is a Python test-side reader (not ported).
    #[test]
    fn test_forged_mysql_float_neighbours_fail_every_later_reader() {
        let neighbours = shapes("e4_neighbour/");
        assert_eq!(neighbours.len(), 26, "the dumped E4_NEIGHBOURS");
        for shape in &neighbours {
            let (outcome, root) = {
                let _select = patch("rows.mysql_float_select", any_select as FloatSelect);
                let outcome = e4(&format!("e4_neighbour/{shape}"));
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    blockers(&outcome)
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            every_later_reader_refuses(shape, &outcome, &root);
        }
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_float_aliases_fail_the_plan_readers_only
    ///
    /// An imported source, a relation alias or an unread window around an E4 cell, forged as
    /// above, fails plain verification and the live template only: its SQL is the direct read's
    /// (EM1), and compiled replay renders the same SQL and its template prepares. The pure
    /// boundary half is a Python test-side reader (not ported).
    #[test]
    fn test_forged_mysql_float_aliases_fail_the_plan_readers_only() {
        let sql = |outcome: &EmissionOutcome| {
            let live = outcome.artifact.clone().expect("an artifact");
            live.base().expect("a base").rendered.sql.clone()
        };
        for shape in ["r17_imported", "row_input_alias", "unread_window"] {
            let (outcome, root) = {
                let _patches = [
                    patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell),
                    patch("verification._mysql_float_shape", any_shape as FloatShape),
                ];
                let outcome = e4(&format!("e4/{shape}"));
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    blockers(&outcome)
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            let live = outcome.artifact.clone().expect("an artifact");
            let base = live.base().expect("a base");
            assert!(
                !verify_project_sql_emission(&live, &base.request).verified(),
                "{shape}"
            );
            let template = prepare_live_template(&artifact(&outcome), None, None, &supported());
            assert_eq!(
                raised(template),
                ("BindingError".to_owned(), "BINDING_ARTIFACT".to_owned()),
                "{shape}"
            );
            let direct = e4("e4_form/EM1");
            assert_eq!(sql(&outcome), sql(&direct), "{shape}");
            let replayed = emit_compiled(&root, &[], None, &ExecArtifactPortImpl)
                .unwrap_or_else(|e| panic!("{shape}: emit_compiled: {e:?}"));
            assert_eq!(replayed.0.rendered.sql, sql(&outcome), "{shape}");
            prepare_compiled_template(&root, &supported())
                .unwrap_or_else(|e| panic!("{shape}: prepare_compiled_template: {e:?}"));
        }
    }

    /// The dumped item's `name` field as a string (`true` for a true flag), if any.
    fn field(key: &str, name: &str) -> Option<String> {
        let doc = document();
        let pyvalue::json::Value::Object(pairs) = get(&doc, key) else {
            panic!("{key}: an object")
        };
        (pairs.iter()).find_map(|(k, v)| match (k, v) {
            (pyvalue::json::Key::Str(k), pyvalue::json::Value::Str(v))
                if k.as_str() == Some(name) =>
            {
                Some(v.as_str().expect("UTF-8").to_owned())
            }
            (pyvalue::json::Key::Str(k), pyvalue::json::Value::Bool(true))
                if k.as_str() == Some(name) =>
            {
                Some("true".to_owned())
            }
            _ => None,
        })
    }

    /// The dumped item's `blockers` pairs.
    fn dumped_blockers(key: &str) -> Vec<(String, String)> {
        let doc = document();
        let pyvalue::json::Value::Array(pairs) = get(get(&doc, key), "blockers") else {
            panic!("{key}: blockers")
        };
        (pairs.iter())
            .map(|pair| match pair {
                pyvalue::json::Value::Array(pair) => (s(&pair[0]), s(&pair[1])),
                _ => panic!("a pair"),
            })
            .collect()
    }

    /// tests/test_execution_compiled_bundle.py::test_each_mysql_e4b_operand_law_refuses_alone
    ///
    /// With emission's cell function taking every Float operation, plain verification's own E4B
    /// operand law refuses each shape (PIE-B1008 `internal_plan_ast_correspondence`); with that law taking
    /// any operands, emission reports main's blockers (`E4BC_REFUSAL_BLOCKERS`).
    #[test]
    fn test_each_mysql_e4b_operand_law_refuses_alone() {
        let operand_law = shapes("e4bc/");
        assert_eq!(operand_law.len(), 6, "the test's own shapes");
        for shape in &operand_law {
            let key = format!("e4bc/{shape}");
            let outcome = {
                let _cell = patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell);
                e4(&key)
            };
            assert!(
                outcome.status == "BLOCKED" && outcome.artifact.is_none(),
                "{shape}"
            );
            let correspondence = vec![(
                "PIE-B1008".to_owned(),
                "internal_plan_ast_correspondence".to_owned(),
            )];
            assert_eq!(blockers(&outcome), correspondence, "{shape}");
            let _shape = patch("verification._mysql_float_shape", any_shape as FloatShape);
            assert_eq!(blockers(&e4(&key)), dumped_blockers(&key), "{shape}");
        }
    }

    /// tests/test_execution_compiled_bundle.py::test_forged_mysql_e4b_cells_fail_every_later_reader
    ///
    /// Each chain B neighbour (`_E4B_FORGED`), emitted while every Float operation is a cell and
    /// verification's operand law takes any operands, has an artifact that every later reader
    /// refuses once the laws are back; an `_E4B_UNFORGEABLE` one reports its other rule's code.
    /// The observation half is a Python test-side reader (not ported).
    #[test]
    fn test_forged_mysql_e4b_cells_fail_every_later_reader() {
        let all = shapes("e4b/");
        let mut forged = 0;
        for shape in &all {
            let key = format!("e4b/{shape}");
            if field(&key, "alias").is_some() {
                continue;
            }
            // A single finite Float can now be distinct. The let still needs both
            // Float laws disabled, so exercise all downstream readers for it too.
            if shape == "distinct" {
                assert_eq!(
                    blockers(&e4(&key)),
                    [("PIE-B1003".into(), "float_operand_not_admitted".into())]
                );
            }
            let unforgeable = field(&key, "unforgeable").filter(|_| shape != "distinct");
            let (outcome, root) = {
                let _patches = [
                    patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell),
                    patch("verification._mysql_float_shape", any_shape as FloatShape),
                ];
                let outcome = e4(&key);
                if let Some(code) = &unforgeable {
                    assert!(outcome.artifact.is_none(), "{shape}");
                    let codes: std::collections::BTreeSet<_> =
                        (outcome.blockers.iter()).map(|b| b.code.clone()).collect();
                    assert_eq!(codes, [code.clone()].into(), "{shape}");
                    continue;
                }
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    blockers(&outcome)
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            forged += 1;
            every_later_reader_refuses(shape, &outcome, &root);
        }
        assert_eq!(
            (all.len(), forged),
            (38, 30),
            "the dumped _E4B_FORGED and _E4B_UNFORGEABLE"
        );
    }

    /// tests/test_execution_compiled_bundle.py::test_a_forged_mysql_e4b_alias_fails_the_plan_readers_only
    ///
    /// A chain B statement over a relation alias of its source or beside an unread window, forged
    /// as above, fails plain verification and the live template only: its SQL is the direct
    /// read's, compiled replay renders the same SQL and its template prepares. The pure-boundary
    /// half is a Python test-side reader (not ported).
    #[test]
    fn test_a_forged_mysql_e4b_alias_fails_the_plan_readers_only() {
        let sql = |outcome: &EmissionOutcome| {
            let live = outcome.artifact.clone().expect("an artifact");
            live.base().expect("a base").rendered.sql.clone()
        };
        for shape in ["relation_alias", "unread_window"] {
            let key = format!("e4b/{shape}");
            assert!(field(&key, "alias").is_some(), "{shape}");
            let (outcome, root) = {
                let _patches = [
                    patch("rows.mysql_float_arithmetic_cell", any_cell as FloatCell),
                    patch("verification._mysql_float_shape", any_shape as FloatShape),
                ];
                let outcome = e4(&key);
                assert!(
                    outcome.artifact.is_some(),
                    "{shape}: {:?}",
                    blockers(&outcome)
                );
                let root = loaded(&outcome);
                (outcome, root)
            };
            let live = outcome.artifact.clone().expect("an artifact");
            let base = live.base().expect("a base");
            assert!(
                !verify_project_sql_emission(&live, &base.request).verified(),
                "{shape}"
            );
            let template = prepare_live_template(&artifact(&outcome), None, None, &supported());
            assert_eq!(
                raised(template),
                ("BindingError".to_owned(), "BINDING_ARTIFACT".to_owned()),
                "{shape}"
            );
            let read = e4("e4b_direct");
            assert_eq!(sql(&outcome), sql(&read), "{shape}");
            let replayed = emit_compiled(&root, &[], None, &ExecArtifactPortImpl)
                .unwrap_or_else(|e| panic!("{shape}: emit_compiled: {e:?}"));
            assert_eq!(replayed.0.rendered.sql, sql(&outcome), "{shape}");
            prepare_compiled_template(&root, &supported())
                .unwrap_or_else(|e| panic!("{shape}: prepare_compiled_template: {e:?}"));
        }
    }
}
