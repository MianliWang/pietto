//! The `reliance` records of a compiled query: what a statement relies on, as a build writes it and
//! as its verification reads it back. And the law of its JOINs, and its grouping sets.

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::_Export;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::_project::project_compiled_verification::{verify_description, verify_export};
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::emit_project_as_main;
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_compiled_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, SchemaError, Value,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_qbir::_project::project_query_block_ir::build_compiled_query_block_ir;

use crate::common::Exec;
use crate::forge_l5fp_plan1::lane::supported;

const POLICY: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::PreserveLiterals;

/// The MySQL statement of one relation of `tests/fixtures/reliances`.
fn emitted(kind: &str, name: &str) -> Arc<EmissionOutcome> {
    emitted_for("mysql", "reliances", kind, name)
}

fn emitted_for(target: &str, project: &str, kind: &str, name: &str) -> Arc<EmissionOutcome> {
    let project = format!("{}/tests/fixtures/{project}", env!("CARGO_MANIFEST_DIR"));
    let (outcome, ..) = emit_project_as_main(
        &project.as_str().into(),
        &"main.pietto".into(),
        kind,
        &name.into(),
        target,
        &"contract.json".into(),
        POLICY,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("not a PostgreSQL or MySQL emission")
    };
    assert_eq!(outcome.status, "VERIFIED", "{name}");
    outcome
}

/// The records of `outcome`, before any check.
fn exported(outcome: &EmissionOutcome) -> Description {
    let artifact = outcome.artifact.as_ref().and_then(|a| a.base());
    let artifact = artifact.expect("an artifact");
    _Export::new(&artifact.arena, artifact, &Exec, supported())
        .and_then(|mut export| export.run())
        .expect("its records")
}

fn record<'a>(description: &'a Description, address: &Value) -> &'a Record {
    (description.records())
        .find(|record| Some(&record.address) == address.address())
        .expect("a record")
}

/// Each reliance of a statement as `source.subject role ...`, a key by its place in the shape and
/// a collation by its field and that word.
fn reliances(outcome: &EmissionOutcome) -> Vec<String> {
    let description = exported(outcome);
    verify_description(&description, &Exec).expect("its own records");
    let text = |value: &Value| match value {
        Value::Str(text) => text.clone(),
        Value::Int(position) => format!("key at {position}"),
        other => panic!("{other:?}"),
    };
    (description.records())
        .filter(|record| record.address.kind == "reliance")
        .map(|item| {
            let get = |name| item.get(name).expect("a field");
            let member = match text(get("kind")).as_str() {
                "unique" => "position",
                _ => "label",
            };
            let source = record(&description, get("source"))
                .get("name")
                .expect("name");
            let subject = record(&description, get("subject"))
                .get(member)
                .expect(member);
            let roles = get("roles").tuple().expect("roles");
            let mut roles: Vec<String> = roles.iter().map(text).collect();
            if text(get("kind")) == "collation" {
                roles.insert(0, "collation".to_owned());
            }
            format!("{}.{} {}", text(source), text(subject), roles.join(" "))
        })
        .collect()
}

#[test]
fn a_build_records_what_the_statement_relies_on() {
    for (kind, name, expected) in [
        ("query", "plain", &["orders.id read"][..]),
        ("query", "nothing", &[]),
        (
            "table",
            "averages",
            &[
                "customers.id read",
                "customers.key at 2 fan_out",
                "customers.region collation group",
                "orders.customer_id read",
            ],
        ),
        // Its SQL reads no aggregate of `averages`, and its groups are unique in any data.
        (
            "query",
            "regions",
            &[
                "customers.id read",
                "customers.region collation compare group",
                "orders.customer_id read",
            ],
        ),
        (
            "query",
            "latest",
            &[
                "orders.customer_id read",
                "orders.placed read",
                "prices.customer_id read",
                "prices.since read",
                "prices.key at 3 asof",
            ],
        ),
        // An aggregate over it relies on the key as the JOIN does, in one role.
        (
            "query",
            "latest_mean",
            &[
                "orders.customer_id read",
                "orders.placed read",
                "prices.customer_id read",
                "prices.since read",
                "prices.key at 3 asof",
            ],
        ),
        ("query", "costs", &["bills.cost read"]),
        // The statement writes the values that it compares `region` with.
        (
            "query",
            "shown",
            &["customers.id read", "customers.region collation compare"],
        ),
    ] {
        assert_eq!(reliances(&emitted(kind, name)), expected, "{name}");
    }
}

/// Two collected lists are compared by their rows in order, so that order must have no ties.
#[test]
fn a_build_records_the_key_that_orders_a_list_it_compares() {
    for project in ["nested/key-group-int", "nested/key-distinct-int"] {
        assert_eq!(
            reliances(&emitted_for("postgres", project, "query", "result")),
            [
                "rows.id read",
                "orders.id read",
                "orders.customer_id read",
                "orders.total read",
                "orders.key at 4 collect_order",
            ],
            "{project}"
        );
    }
}

/// `description` with its `reliance` records changed by `change`.
fn forged(description: &Description, change: impl Fn(&mut Vec<Record>)) -> Description {
    forged_in("reliance", description, change)
}

/// [`forged`] for the records of `kind`.
fn forged_in(
    kind: &str,
    description: &Description,
    change: impl Fn(&mut Vec<Record>),
) -> Description {
    let mut forged = description.clone();
    let own = |record: &Record| record.address.kind == kind;
    let member = (forged.members.iter_mut())
        .map(|(_, records)| records)
        .find(|records| records.iter().any(|r| own(r)))
        .expect("their member");
    let mut records: Vec<Record> = (member.iter().filter(|r| own(r)))
        .map(|r| (**r).clone())
        .collect();
    member.retain(|record| !own(record));
    change(&mut records);
    for (position, record) in (0..).zip(&mut records) {
        record.address = Address::new(kind, position);
    }
    member.extend(records.into_iter().map(Arc::new));
    forged
}

fn refusal<T>(result: Result<T, SchemaError>) -> String {
    match result {
        Ok(_) => "accepted".to_owned(),
        Err(SchemaError::Compiled(error)) => error.0,
        Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => name.to_owned(),
    }
}

#[test]
fn verification_refuses_records_that_say_another_reliance() {
    const KIND: usize = 0;
    const SUBJECT: usize = 2;
    const ROLES: usize = 3;
    let outcome = emitted("table", "averages");
    let artifact = outcome
        .artifact
        .as_ref()
        .and_then(|a| a.base())
        .expect("one");
    let description = exported(&outcome);
    let roles = |words: &[&str]| Value::Tuple(words.iter().map(|word| Value::str(word)).collect());
    let nullable = (description.records())
        .find(|r| r.address.kind == "field" && r.get("label") == Ok(&Value::str("region")))
        .map(|r| (r.get("source").expect("source").clone(), r.address.clone()))
        .expect("customers.region");
    type Change<'a> = Box<dyn Fn(&mut Vec<Record>) + 'a>;
    let changes: [(&str, &str, Change); 12] = [
        ("none", "accepted", Box::new(|_| {})),
        (
            "a read field is left out",
            "COMPILED_RELIANCE_FIELDS",
            Box::new(|records| drop(records.remove(0))),
        ),
        (
            "a field that may be NULL",
            "COMPILED_RELIANCE_FIELDS",
            Box::new(|records| {
                let mut more = records[0].clone();
                more.values[1] = nullable.0.clone();
                more.values[SUBJECT] = Value::Address(nullable.1.clone());
                records.push(more);
            }),
        ),
        (
            "a bounding key without its fields",
            "COMPILED_RELIANCE_FIELDS",
            Box::new(|records| records[1].values[ROLES] = roles(&["sum_bound"])),
        ),
        (
            "one fact twice",
            "COMPILED_RELIANCE_REPEATED",
            Box::new(|records| records.push(records[1].clone())),
        ),
        (
            "the collation of a group key is left out",
            "COMPILED_RELIANCE_COLLATIONS",
            Box::new(|records| drop(records.remove(2))),
        ),
        (
            "the collation of a group key has another role",
            "COMPILED_RELIANCE_COLLATIONS",
            Box::new(|records| records[2].values[ROLES] = roles(&["order"])),
        ),
        (
            "a collation that no operation compares by",
            "COMPILED_RELIANCE_COLLATIONS",
            Box::new(|records| {
                let mut more = records[2].clone();
                more.values[SUBJECT] = records[0].values[SUBJECT].clone();
                records.push(more);
            }),
        ),
        (
            "an unknown role",
            "COMPILED_RELIANCE",
            Box::new(|records| records[1].values[ROLES] = roles(&["fan-out"])),
        ),
        (
            "no role",
            "COMPILED_RELIANCE",
            Box::new(|records| records[1].values[ROLES] = roles(&[])),
        ),
        (
            "an unknown kind",
            "COMPILED_RELIANCE",
            Box::new(|records| records[0].values[KIND] = Value::str("not_null")),
        ),
        (
            "a key that is not there",
            "COMPILED_MISSING_REFERENCE",
            Box::new(|records| {
                records[1].values[SUBJECT] = Value::Address(Address::new("source_unique", 99));
            }),
        ),
    ];
    for (name, expected, change) in changes {
        let forged = forged(&description, change);
        assert_eq!(
            refusal(verify_description(&forged, &Exec)),
            expected,
            "{name}"
        );
    }

    // The records alone do not say which keys a proof used; the artifact does.
    let changes: [(&str, &str, Change); 3] = [
        ("none", "accepted", Box::new(|_| {})),
        (
            "the key is left out",
            "COMPILED_EXPORT_RELIANCE_INVENTORY",
            Box::new(|records| drop(records.remove(1))),
        ),
        (
            "the key has another role",
            "COMPILED_EXPORT_RELIANCE",
            Box::new(|records| records[1].values[ROLES] = roles(&["asof"])),
        ),
    ];
    for (name, expected, change) in changes {
        let forged = forged(&description, change);
        let verified = verify_export(&forged, &artifact.arena, artifact, None, None, &Exec);
        assert_eq!(refusal(verified), expected, "{name}");
    }
}

/// A route asks its server for the time zones that a statement converts in: those that its calls
/// name, by a literal or by a `let` name of one, without `"UTC"` and without what it does not read.
#[test]
fn a_build_records_the_time_zones_of_its_conversions() {
    let description = exported(&emitted("query", "zones"));
    let named = |description: &Description| -> Vec<Value> {
        let records = description.records();
        let own = records.filter(|record| record.address.kind == "time_zone");
        own.map(|record| record.get("name").expect("a name").clone())
            .collect()
    };
    let mut zones = named(&description);
    zones.sort_by_key(|zone| format!("{zone:?}"));
    assert_eq!(zones, ["Asia/Tokyo", "Europe/Paris"].map(Value::str));
    assert_eq!(named(&exported(&emitted("query", "plain"))), []);
    let another = |zone: &'static str| {
        move |records: &mut Vec<Record>| records[0].values[0] = Value::str(zone)
    };
    let left_out = |records: &mut Vec<Record>| drop(records.remove(0));
    let twice = |records: &mut Vec<Record>| records.push(records[0].clone());
    let changes: [(&str, Description); 6] = [
        ("accepted", description.clone()),
        (
            "COMPILED_TIME_ZONES",
            forged_in("time_zone", &description, left_out),
        ),
        (
            "COMPILED_TIME_ZONES",
            forged_in("time_zone", &description, another("Asia/Seoul")),
        ),
        (
            "COMPILED_TIME_ZONE",
            forged_in("time_zone", &description, another("UTC")),
        ),
        (
            "COMPILED_TIME_ZONE",
            forged_in("time_zone", &description, another("Mars/Base' OR '1")),
        ),
        (
            "COMPILED_TIME_ZONE_REPEATED",
            forged_in("time_zone", &description, twice),
        ),
    ];
    for (expected, forged) in changes {
        assert_eq!(refusal(verify_description(&forged, &Exec)), expected);
    }
}

/// An asof JOIN has a law of its own: a build that does not know a law refuses the record, and so
/// does each check that the law does not hold for. The asof JOIN of an older build has the law of
/// every JOIN, and still its own SQL.
#[test]
fn verification_refuses_a_join_record_of_another_law() {
    let unknown = "COMPILED_JOIN_LAW";
    for (kind, name, own, other, other_emitted) in [
        ("query", "latest", "latest_row", "current", "accepted"),
        (
            "table",
            "averages",
            "current",
            "latest_row",
            "COMPILED_JOIN_LATEST_ROW",
        ),
    ] {
        let outcome = emitted(kind, name);
        let artifact = outcome.artifact.as_ref().and_then(|a| a.base());
        let artifact = artifact.expect("an artifact");
        let description = exported(&outcome);
        for (law, described, exported, emitted) in [
            (own, "accepted", "accepted", "accepted"),
            (other, "accepted", "COMPILED_EXPORT_JOIN_LAW", other_emitted),
            ("next_row", unknown, unknown, unknown),
        ] {
            let mut forged = description.clone();
            let joins = (forged.members.iter_mut())
                .flat_map(|(_, records)| records)
                .filter(|record| record.address.kind == "join");
            for join in joins {
                let position = join
                    .values
                    .iter()
                    .position(|value| *value == Value::str(own));
                Arc::make_mut(join).values[position.expect("a law")] = Value::str(law);
            }
            assert_eq!(
                refusal(verify_description(&forged, &Exec)),
                described,
                "{name}: {law}"
            );
            let verified = verify_export(&forged, &artifact.arena, artifact, None, None, &Exec);
            assert_eq!(refusal(verified), exported, "{name}: {law}");
            let check = Arc::new(DescriptionCheckImpl(Exec));
            let sql = CompiledProjectInput::new(Arc::new(forged), check)
                .and_then(|root| emit_compiled(&root, &[], None, &Exec));
            assert_eq!(refusal(sql), emitted, "{name}: {law}");
        }
    }
}

/// The records alone prove that the asof JOIN of `latest_mean` repeats no earlier row: its law, and
/// a key of its source within its equalities and its time. A binding that loses such a proof is
/// refused.
#[test]
fn a_compiled_aggregate_after_an_asof_join_proves_its_one_latest_row() {
    let comparison = |token: &str| Value::Tuple(vec![Value::str("comparison"), Value::str(token)]);
    for (own, other, proved) in [
        (Value::str("latest_row"), Value::str("latest_row"), true),
        (Value::str("latest_row"), Value::str("current"), false),
        (comparison(">="), comparison(">"), false),
    ] {
        let mut changed = exported(&emitted("query", "latest_mean"));
        let records = changed.members.iter_mut().flat_map(|(_, records)| records);
        for value in records.flat_map(|record| &mut Arc::make_mut(record).values) {
            if *value == own {
                *value = other.clone();
            }
        }
        let check = Arc::new(DescriptionCheckImpl(Exec));
        let root = CompiledProjectInput::new(Arc::new(changed), check).expect("its records");
        let planned = || -> Result<_, SchemaError> {
            let completed = derive_compiled_semantics(&CompletionPortImpl, &root, &[], None)?;
            let ir = build_compiled_query_block_ir(&completed)?;
            build_compiled_sql_plan(&CompletionPortImpl, &ir)
        };
        let plan = planned().expect("its plan");
        let linkages: Vec<_> = (plan.aggregate_evidence.iter())
            .flat_map(|evidence| &evidence.grain_linkages)
            .map(|linkage| linkage.requirements.is_empty())
            .collect();
        assert_eq!(linkages, [proved], "{other:?}");
    }
}

#[test]
fn a_relationship_in_an_aggregate_belongs_to_its_argument() {
    let outcome = emitted("query", "weighted");
    let artifact = outcome
        .artifact
        .as_ref()
        .and_then(|a| a.base())
        .expect("an artifact");
    let description = exported(&outcome);
    verify_export(&description, &artifact.arena, artifact, None, None, &Exec)
        .expect("a relationship in the second sum");
    for (field, value, reason) in [
        (1, Value::Str("select".into()), "COMPILED_PREDICATE_ROLE"),
        (2, Value::Int(0), "COMPILED_PREDICATE_ROOT"),
        (2, Value::Int(2), "COMPILED_PREDICATE_ROOT"),
    ] {
        let changed = forged_in("predicate_call", &description, |calls| {
            calls[0].values[field] = value.clone();
        });
        assert_eq!(refusal(verify_description(&changed, &Exec)), reason);
    }
    let check = Arc::new(DescriptionCheckImpl(Exec));
    let (again, _) = CompiledProjectInput::new(Arc::new(description), check)
        .and_then(|root| emit_compiled(&root, &[], None, &Exec))
        .expect("replay both sums");
    assert_eq!(again.rendered.sql, artifact.rendered.sql);
}

/// The records say of what sets the groups are: a page built from others would lose a total, have one
/// twice, or name another key in a flag.
#[test]
fn verification_refuses_records_of_other_grouping_sets() {
    let outcome = emitted("query", "levels");
    let artifact = outcome.artifact.as_ref().and_then(|a| a.base());
    let artifact = artifact.expect("an artifact");
    let description = exported(&outcome);
    let keys = |places: &[i64]| Value::Tuple(places.iter().copied().map(Value::Int).collect());
    let (sets, flags) = ("COMPILED_GROUPING_SETS", "COMPILED_GROUPING_FLAG");
    type Change<'a> = Box<dyn Fn(&mut Vec<Record>) + 'a>;
    let stage = "COMPILED_EXPORT_AGGREGATE_STAGE";
    // Of (region, id), (region) and ().
    let changes: [(&str, &str, &str, Change); 11] = [
        ("grouping_set", "accepted", "accepted", Box::new(|_| {})),
        (
            "grouping_set",
            "accepted",
            stage,
            Box::new(|sets| drop(sets.pop())),
        ),
        (
            "grouping_set",
            sets,
            sets,
            Box::new(|sets| sets.truncate(1)),
        ),
        (
            "grouping_set",
            "accepted",
            stage,
            Box::new(|sets| sets[1].values[2] = keys(&[1])),
        ),
        (
            "grouping_set",
            sets,
            sets,
            Box::new(|sets| sets[1].values[2] = keys(&[0, 1])),
        ),
        (
            "grouping_set",
            sets,
            sets,
            Box::new(|sets| sets[1].values[2] = keys(&[2])),
        ),
        (
            "grouping_set",
            sets,
            sets,
            Box::new(|sets| sets[0].values[2] = keys(&[1, 0])),
        ),
        (
            "grouping_set",
            sets,
            sets,
            Box::new(|sets| sets[1].values[1] = Value::Int(2)),
        ),
        (
            "grouping_flag",
            flags,
            flags,
            Box::new(|flags| flags.clear()),
        ),
        (
            "grouping_flag",
            flags,
            flags,
            Box::new(|flags| flags[0].values[1] = keys(&[0, 2])),
        ),
        (
            "grouping_flag",
            "accepted",
            "COMPILED_EXPORT_AGGREGATE",
            Box::new(|flags| flags[0].values[1] = keys(&[1, 0])),
        ),
    ];
    for (at, (kind, described, exported, change)) in changes.into_iter().enumerate() {
        let forged = forged_in(kind, &description, change);
        assert_eq!(
            refusal(verify_description(&forged, &Exec)),
            described,
            "{at} {kind}"
        );
        let verified = verify_export(&forged, &artifact.arena, artifact, None, None, &Exec);
        assert_eq!(refusal(verified), exported, "{at} {kind}");
    }
    let check = Arc::new(DescriptionCheckImpl(Exec));
    let (again, _) = CompiledProjectInput::new(Arc::new(description), check)
        .and_then(|root| emit_compiled(&root, &[], None, &Exec))
        .expect("the statement of the records");
    assert_eq!(again.rendered.sql, artifact.rendered.sql);
}
